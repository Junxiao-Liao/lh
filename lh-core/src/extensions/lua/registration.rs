use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use mlua::{Function, Lua, RegistryKey, Value};
use rust_i18n::t;

use crate::{
    extensions::{
        capability::registration::{
            CatalogReaderRegistration, CommandRegistration, HookKind, HookRegistration,
            Registration, ToolRegistration,
        },
        manifest::Kind,
        strings::REGISTRATION_UNDECLARED,
    },
    lua::{LuaError, from_lua},
    tools::ToolRole,
};

#[derive(Default)]
pub(super) struct Handlers {
    pub tools: HashMap<String, Arc<RegistryKey>>,
    pub commands: HashMap<String, Arc<RegistryKey>>,
    pub hooks: HashMap<HookKind, Arc<RegistryKey>>,
    pub readers: HashMap<String, Arc<RegistryKey>>,
}

pub(super) struct RegistrationCollector {
    kinds: Vec<Kind>,
    registrations: Mutex<Vec<Registration>>,
    handlers: Arc<Mutex<Handlers>>,
}

impl RegistrationCollector {
    pub(super) fn new(kinds: Vec<Kind>, handlers: Arc<Mutex<Handlers>>) -> Self {
        Self {
            kinds,
            registrations: Mutex::new(Vec::new()),
            handlers,
        }
    }

    pub(super) fn take_registrations(&self) -> Vec<Registration> {
        std::mem::take(
            &mut *self
                .registrations
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }

    fn check_kind(&self, kind: Kind) -> mlua::Result<()> {
        if self.kinds.contains(&kind) {
            return Ok(());
        }
        Err(mlua::Error::RuntimeError(
            t!(
                REGISTRATION_UNDECLARED,
                name = "extension",
                kind = kind.as_str()
            )
            .to_string(),
        ))
    }

    fn push(&self, registration: Registration) {
        self.registrations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(registration);
    }
}

pub(super) fn bind(lua: &Lua, collector: &Arc<RegistrationCollector>) -> Result<(), LuaError> {
    let register_tool = lua.create_function({
        let collector = Arc::clone(collector);
        move |lua,
              (name, description, schema, handler, options): (
            String,
            String,
            Value,
            Function,
            Option<Value>,
        )| {
            collector.check_kind(Kind::Tool)?;
            let input_schema = from_lua(schema).map_err(|error| lua_error(&error))?;
            let role = parse_tool_role(options)?;
            let key = Arc::new(lua.create_registry_value(handler)?);
            collector
                .handlers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .tools
                .insert(name.clone(), key);
            collector.push(Registration::Tool(ToolRegistration {
                name,
                description,
                input_schema,
                role,
            }));
            Ok(true)
        }
    })?;
    lua.globals().set("register_tool", register_tool)?;

    let register_command = lua.create_function({
        let collector = Arc::clone(collector);
        move |lua, (name, description, handler): (String, String, Function)| {
            collector.check_kind(Kind::Command)?;
            let key = Arc::new(lua.create_registry_value(handler)?);
            collector
                .handlers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .commands
                .insert(name.clone(), key);
            collector.push(Registration::Command(CommandRegistration {
                name,
                description,
            }));
            Ok(true)
        }
    })?;
    lua.globals().set("register_command", register_command)?;

    let register_hook = lua.create_function({
        let collector = Arc::clone(collector);
        move |lua, (name, handler): (String, Function)| {
            collector.check_kind(Kind::Hook)?;
            let hook = HookKind::parse(&name).ok_or_else(|| {
                mlua::Error::RuntimeError(
                    t!(
                        crate::extensions::strings::UNKNOWN_HOOK,
                        name = name.as_str()
                    )
                    .to_string(),
                )
            })?;
            let key = Arc::new(lua.create_registry_value(handler)?);
            collector
                .handlers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .hooks
                .insert(hook, key);
            collector.push(Registration::Hook(HookRegistration { hook }));
            Ok(true)
        }
    })?;
    lua.globals().set("register_hook", register_hook)?;

    let register_catalog_reader = lua.create_function({
        let collector = Arc::clone(collector);
        move |lua, (name, handler): (String, Function)| {
            collector.check_kind(Kind::CatalogReader)?;
            let key = Arc::new(lua.create_registry_value(handler)?);
            collector
                .handlers
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .readers
                .insert(name.clone(), key);
            collector.push(Registration::CatalogReader(CatalogReaderRegistration {
                name,
            }));
            Ok(true)
        }
    })?;
    lua.globals()
        .set("register_catalog_reader", register_catalog_reader)?;
    Ok(())
}

fn parse_tool_role(options: Option<Value>) -> mlua::Result<ToolRole> {
    let Some(options) = options else {
        return Ok(ToolRole::General);
    };
    if matches!(options, Value::Nil) {
        return Ok(ToolRole::General);
    }
    let json = from_lua(options).map_err(|error| lua_error(&error))?;
    let role_str = match &json {
        serde_json::Value::String(text) => Some(text.as_str()),
        serde_json::Value::Object(map) => map.get("role").and_then(serde_json::Value::as_str),
        _ => {
            return Err(mlua::Error::RuntimeError(
                t!(crate::extensions::strings::REGISTER_TOOL_ROLE_TYPE).to_string(),
            ));
        }
    };
    match role_str {
        None => Ok(ToolRole::General),
        Some(text) => ToolRole::parse(text).ok_or_else(|| {
            mlua::Error::RuntimeError(
                t!(crate::extensions::strings::UNKNOWN_TOOL_ROLE, role = text).to_string(),
            )
        }),
    }
}

fn lua_error(error: &LuaError) -> mlua::Error {
    mlua::Error::RuntimeError(error.to_string())
}
