use std::sync::{Arc, atomic::AtomicBool};

use mlua::{Function, Lua, Value};
use rust_i18n::t;
use serde_json::Value as Json;
use tokio::sync::{Mutex, mpsc};
use tokio_util::sync::CancellationToken;

use crate::{
    extensions::{
        capability::registration::{HookKind, Registration},
        lua::{
            primitives::{self, EffectRequest, EffectSlot},
            registration::{self, Handlers, RegistrationCollector},
        },
        manifest::{Kind, Primitive},
        strings::{
            RUNTIME_BUDGET, RUNTIME_CANCELLED, RUNTIME_CRASHED, RUNTIME_HANDLER, RUNTIME_MEMORY,
        },
    },
    lua::{InstructionBudget, LuaError, bind_json, from_lua, sandboxed_state, to_lua},
};

const EXTENSION_INSTRUCTION_BUDGET: u64 = 1_000_000_000;

#[async_trait::async_trait]
pub trait EffectHandler: Send {
    async fn handle(&mut self, primitive: &str, arguments: &Json) -> Result<Json, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeError {
    Budget,
    Cancelled,
    Memory,
    Handler(String),
    Crashed,
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Budget => t!(RUNTIME_BUDGET).to_string(),
            Self::Cancelled => t!(RUNTIME_CANCELLED).to_string(),
            Self::Memory => t!(RUNTIME_MEMORY).to_string(),
            Self::Handler(detail) => t!(RUNTIME_HANDLER, detail = detail.as_str()).to_string(),
            Self::Crashed => t!(RUNTIME_CRASHED).to_string(),
        };
        formatter.write_str(&text)
    }
}

impl std::error::Error for RuntimeError {}

struct ExtensionSource {
    chunk_name: String,
    entry: String,
    kinds: Vec<Kind>,
    declared: Vec<Primitive>,
    config_key_names: Vec<String>,
}

struct LoadedState {
    handlers: Arc<std::sync::Mutex<Handlers>>,
    effect_slot: EffectSlot,
    lua: Lua,
}

impl LoadedState {
    async fn load(
        source: &ExtensionSource,
        budget: &InstructionBudget,
    ) -> Result<(Self, Vec<Registration>), RuntimeError> {
        let (state, collector) =
            Self::prepare(source, budget).map_err(|error| classify_setup(budget, &error))?;
        state
            .lua
            .load(&source.entry)
            .set_name(&source.chunk_name)
            .into_function()
            .map_err(|error| classify(budget, error))?
            .call_async::<Value>(())
            .await
            .map_err(|error| classify(budget, error))?;
        Ok((state, collector.take_registrations()))
    }

    fn prepare(
        source: &ExtensionSource,
        budget: &InstructionBudget,
    ) -> Result<(Self, Arc<RegistrationCollector>), LuaError> {
        let lua = sandboxed_state(budget)?;
        bind_json(&lua)?;
        let handlers = Arc::new(std::sync::Mutex::new(Handlers::default()));
        let collector = Arc::new(RegistrationCollector::new(
            source.kinds.clone(),
            source.config_key_names.clone(),
            Arc::clone(&handlers),
        ));
        registration::bind(&lua, &collector)?;
        let effect_slot: EffectSlot = Arc::new(std::sync::Mutex::new(None));
        primitives::bind(
            &lua,
            &source.declared,
            !source.config_key_names.is_empty(),
            Arc::clone(&effect_slot),
        )?;
        Ok((
            Self {
                handlers,
                effect_slot,
                lua,
            },
            collector,
        ))
    }

    fn set_effect_sender(&self, sender: Option<mpsc::UnboundedSender<EffectRequest>>) {
        *self
            .effect_slot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = sender;
    }
}

struct DispatchRequest<'a> {
    event: &'a str,
    payload: Json,
    effects: &'a mut dyn EffectHandler,
    receiver: &'a mut mpsc::UnboundedReceiver<EffectRequest>,
    cancel: &'a CancellationToken,
}

pub struct ExtensionRuntime {
    source: Arc<ExtensionSource>,
    state: Mutex<Option<LoadedState>>,
}

impl ExtensionRuntime {
    pub async fn load(
        chunk_name: &str,
        entry: &str,
        kinds: Vec<Kind>,
        declared: Vec<Primitive>,
        config_key_names: Vec<String>,
        interrupt: Arc<AtomicBool>,
    ) -> Result<(Self, Vec<Registration>), RuntimeError> {
        let source = ExtensionSource {
            chunk_name: chunk_name.to_owned(),
            entry: entry.to_owned(),
            kinds,
            declared,
            config_key_names,
        };
        let budget = InstructionBudget::new(EXTENSION_INSTRUCTION_BUDGET, interrupt);
        let (state, registrations) = LoadedState::load(&source, &budget).await?;
        Ok((
            Self {
                source: Arc::new(source),
                state: Mutex::new(Some(state)),
            },
            registrations,
        ))
    }

    pub(crate) fn with_own_state(&self) -> Self {
        Self {
            source: Arc::clone(&self.source),
            state: Mutex::new(None),
        }
    }

    pub async fn dispatch(
        &self,
        event: &str,
        payload: Json,
        effects: &mut dyn EffectHandler,
        cancel: &CancellationToken,
    ) -> Result<Json, RuntimeError> {
        if cancel.is_cancelled() {
            return Err(RuntimeError::Cancelled);
        }
        let mut guard = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(RuntimeError::Cancelled),
            guard = self.state.lock() => guard,
        };
        let budget =
            InstructionBudget::for_async_call(EXTENSION_INSTRUCTION_BUDGET, cancel.clone());
        let state = match guard.take() {
            Some(state) => {
                budget
                    .install(&state.lua)
                    .map_err(|error| classify_setup(&budget, &error))?;
                guard.insert(state)
            }
            None => guard.insert(LoadedState::load(&self.source, &budget).await?.0),
        };
        let (sender, mut receiver) = mpsc::unbounded_channel::<EffectRequest>();
        state.set_effect_sender(Some(sender));
        let result = Self::dispatch_inner(
            state,
            &budget,
            DispatchRequest {
                event,
                payload,
                effects,
                receiver: &mut receiver,
                cancel,
            },
        )
        .await;
        state.set_effect_sender(None);
        if matches!(result, Err(RuntimeError::Memory | RuntimeError::Crashed)) {
            *guard = None;
        }
        result
    }

    async fn dispatch_inner(
        state: &LoadedState,
        budget: &InstructionBudget,
        request: DispatchRequest<'_>,
    ) -> Result<Json, RuntimeError> {
        let DispatchRequest {
            event,
            payload,
            effects,
            receiver,
            cancel,
        } = request;
        let (key, argument) = {
            let handlers = state
                .handlers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match event {
                "tool-call" => {
                    let name = payload
                        .get("tool-name")
                        .and_then(Json::as_str)
                        .unwrap_or_default();
                    (
                        handlers.tools.get(name).cloned(),
                        payload.get("arguments").cloned().unwrap_or(Json::Null),
                    )
                }
                "command" => {
                    let name = payload
                        .get("name")
                        .and_then(Json::as_str)
                        .unwrap_or_default();
                    (
                        handlers.commands.get(name).cloned(),
                        payload.get("arguments").cloned().unwrap_or(Json::Null),
                    )
                }
                "read-catalog" => {
                    let name = payload
                        .get("name")
                        .and_then(Json::as_str)
                        .unwrap_or_default();
                    (
                        handlers.readers.get(name).cloned(),
                        payload.get("body").cloned().unwrap_or(Json::Null),
                    )
                }
                hook => {
                    let kind = HookKind::parse(hook).ok_or_else(|| {
                        RuntimeError::Handler(
                            t!(crate::extensions::strings::UNKNOWN_EVENT, hook = hook).to_string(),
                        )
                    })?;
                    (handlers.hooks.get(&kind).cloned(), payload)
                }
            }
        };
        let key = key.ok_or_else(|| {
            RuntimeError::Handler(
                t!(crate::extensions::strings::NO_HANDLER, event = event).to_string(),
            )
        })?;
        let function: Function = state
            .lua
            .registry_value(&key)
            .map_err(|error| classify(budget, error))?;
        let argument = to_lua(&state.lua, &argument)
            .map_err(|error| RuntimeError::Handler(error.to_string()))?;
        let mut call = Box::pin(function.call_async::<Value>(argument));
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(RuntimeError::Cancelled),
                result = &mut call => {
                    return match result {
                        Ok(value) => from_lua(value)
                            .map_err(|error| RuntimeError::Handler(error.to_string())),
                        Err(error) => Err(classify(budget, error)),
                    };
                }
                request = receiver.recv() => match request {
                    Some(request) => {
                        let response = effects.handle(&request.primitive, &request.arguments).await;
                        let _ = request.response.send(response);
                    }
                    None => return Err(RuntimeError::Crashed),
                },
            }
        }
    }
}

fn classify_setup(budget: &InstructionBudget, error: &LuaError) -> RuntimeError {
    budget_failure(budget).unwrap_or(match error {
        LuaError::Budget => RuntimeError::Budget,
        LuaError::Cancelled => RuntimeError::Cancelled,
        LuaError::Memory => RuntimeError::Memory,
        LuaError::Runtime(_) => RuntimeError::Crashed,
    })
}

fn classify(budget: &InstructionBudget, error: mlua::Error) -> RuntimeError {
    budget_failure(budget).unwrap_or_else(|| match error {
        mlua::Error::CallbackError { cause, .. } => classify(budget, (*cause).clone()),
        mlua::Error::MemoryError(_) => RuntimeError::Memory,
        mlua::Error::RuntimeError(message) | mlua::Error::SyntaxError { message, .. } => {
            RuntimeError::Handler(message)
        }
        other => RuntimeError::Handler(other.to_string()),
    })
}

fn budget_failure(budget: &InstructionBudget) -> Option<RuntimeError> {
    budget.failure().map(|failure| match failure {
        LuaError::Budget => RuntimeError::Budget,
        LuaError::Cancelled => RuntimeError::Cancelled,
        _ => RuntimeError::Crashed,
    })
}
