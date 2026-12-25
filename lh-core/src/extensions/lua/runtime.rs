use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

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
            RUNTIME_BUDGET, RUNTIME_CANCELLED, RUNTIME_CRASHED, RUNTIME_DISABLED, RUNTIME_HANDLER,
            RUNTIME_MEMORY,
        },
    },
    lua::{InstructionBudget, LuaError, bind_json, from_lua, sandboxed_state, to_lua},
};

pub(super) const EXTENSION_MEMORY_LIMIT: usize = 8 << 20;
pub(super) const EXTENSION_INSTRUCTION_BUDGET: u64 = 10_000_000;

#[async_trait::async_trait]
pub trait EffectHandler: Send {
    async fn handle(&mut self, primitive: &str, arguments: &Json) -> Result<Json, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeError {
    Disabled,
    Budget,
    Cancelled,
    Memory,
    Handler(String),
    Crashed,
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::Disabled => t!(RUNTIME_DISABLED).to_string(),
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

struct Inner {
    handlers: Arc<std::sync::Mutex<Handlers>>,
    lua: Lua,
}

struct DispatchRequest<'a> {
    event: &'a str,
    payload: Json,
    effects: &'a mut dyn EffectHandler,
    receiver: &'a mut mpsc::UnboundedReceiver<EffectRequest>,
    cancel: &'a CancellationToken,
}

pub struct ExtensionRuntime {
    inner: Mutex<Option<Inner>>,
    disabled: Arc<AtomicBool>,
    budget: InstructionBudget,
    effect_slot: EffectSlot,
}

impl ExtensionRuntime {
    pub async fn load(
        entry: &str,
        kinds: Vec<Kind>,
        declared: Vec<Primitive>,
        interrupt: Arc<AtomicBool>,
    ) -> Result<(Self, Vec<Registration>), RuntimeError> {
        Self::load_named("@main.lua", entry, kinds, declared, Vec::new(), interrupt).await
    }

    pub async fn load_named(
        chunk_name: &str,
        entry: &str,
        kinds: Vec<Kind>,
        declared: Vec<Primitive>,
        config_key_names: Vec<String>,
        interrupt: Arc<AtomicBool>,
    ) -> Result<(Self, Vec<Registration>), RuntimeError> {
        let budget = InstructionBudget::new(EXTENSION_INSTRUCTION_BUDGET, interrupt);
        let lua = sandboxed_state(EXTENSION_MEMORY_LIMIT, &budget)
            .map_err(|error| Self::classify_static(&budget, &error))?;
        bind_json(&lua).map_err(|error| Self::classify_static(&budget, &error))?;
        let handlers = Arc::new(std::sync::Mutex::new(Handlers::default()));
        let has_config = !config_key_names.is_empty();
        let collector = Arc::new(RegistrationCollector::new(
            kinds,
            config_key_names,
            Arc::clone(&handlers),
        ));
        registration::bind(&lua, &collector)
            .map_err(|error| Self::classify_static(&budget, &error))?;
        let effect_slot: EffectSlot = Arc::new(std::sync::Mutex::new(None));
        primitives::bind(&lua, &declared, has_config, Arc::clone(&effect_slot))
            .map_err(|error| Self::classify_static(&budget, &error))?;
        let runtime = Self {
            inner: Mutex::new(Some(Inner { handlers, lua })),
            disabled: Arc::new(AtomicBool::new(false)),
            budget,
            effect_slot,
        };
        let registrations = runtime.run_entry(chunk_name, entry, collector).await?;
        Ok((runtime, registrations))
    }

    async fn run_entry(
        &self,
        chunk_name: &str,
        entry: &str,
        collector: Arc<RegistrationCollector>,
    ) -> Result<Vec<Registration>, RuntimeError> {
        let mut guard = self.inner.lock().await;
        let inner = guard.as_mut().ok_or(RuntimeError::Disabled)?;
        self.budget.reset();
        let function = inner
            .lua
            .load(entry)
            .set_name(chunk_name)
            .into_function()
            .map_err(|error| self.classify(error))?;
        let result = function.call_async::<Value>(()).await;
        if let Err(error) = result {
            let classified = self.classify(error);
            if !matches!(classified, RuntimeError::Handler(_)) {
                self.disabled.store(true, Ordering::SeqCst);
            }
            return Err(classified);
        }
        Ok(collector.take_registrations())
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
            guard = self.inner.lock() => guard,
        };
        if self.disabled.load(Ordering::SeqCst) {
            return Err(RuntimeError::Disabled);
        }
        let inner = guard.as_mut().ok_or(RuntimeError::Disabled)?;
        self.budget.reset();
        let (sender, mut receiver) = mpsc::unbounded_channel::<EffectRequest>();
        *self
            .effect_slot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(sender);
        let result = Self::dispatch_inner(
            inner,
            &self.budget,
            DispatchRequest {
                event,
                payload,
                effects,
                receiver: &mut receiver,
                cancel,
            },
        )
        .await;
        *self
            .effect_slot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                if matches!(error, RuntimeError::Memory | RuntimeError::Crashed) {
                    self.disabled.store(true, Ordering::SeqCst);
                }
                Err(error)
            }
        }
    }

    async fn dispatch_inner(
        inner: &mut Inner,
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
            let handlers = inner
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
        let function: Function = inner
            .lua
            .registry_value(&key)
            .map_err(|error| Self::classify_with(budget, error))?;
        let argument = to_lua(&inner.lua, &argument)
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
                        Err(error) => Err(Self::classify_with(budget, error)),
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

    fn classify(&self, error: mlua::Error) -> RuntimeError {
        Self::classify_with(&self.budget, error)
    }

    fn classify_static(budget: &InstructionBudget, error: &LuaError) -> RuntimeError {
        if let Some(failure) = budget.failure() {
            return match failure {
                LuaError::Budget => RuntimeError::Budget,
                LuaError::Cancelled => RuntimeError::Cancelled,
                _ => RuntimeError::Crashed,
            };
        }
        match error {
            LuaError::Budget => RuntimeError::Budget,
            LuaError::Cancelled => RuntimeError::Cancelled,
            LuaError::Memory => RuntimeError::Memory,
            LuaError::Runtime(_) => RuntimeError::Crashed,
        }
    }

    fn classify_with(budget: &InstructionBudget, error: mlua::Error) -> RuntimeError {
        if let Some(failure) = budget.failure() {
            return match failure {
                LuaError::Budget => RuntimeError::Budget,
                LuaError::Cancelled => RuntimeError::Cancelled,
                _ => RuntimeError::Crashed,
            };
        }
        match error {
            mlua::Error::CallbackError { cause, .. } => {
                Self::classify_with(budget, (*cause).clone())
            }
            mlua::Error::MemoryError(_) => RuntimeError::Memory,
            mlua::Error::RuntimeError(message) => RuntimeError::Handler(message),
            mlua::Error::SyntaxError { message, .. } => RuntimeError::Handler(message),
            _ => RuntimeError::Crashed,
        }
    }

    pub async fn close(&self) {
        self.disabled.store(true, Ordering::SeqCst);
        *self.inner.lock().await = None;
    }
}

impl Drop for ExtensionRuntime {
    fn drop(&mut self) {
        self.disabled.store(true, Ordering::SeqCst);
    }
}
