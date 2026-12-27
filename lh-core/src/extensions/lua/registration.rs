use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use mlua::{Function, Lua, RegistryKey, Value};
use rust_i18n::t;
use serde_json::{Map, Value as Json};

use crate::{
    extensions::{
        capability::registration::{
            CatalogReaderRegistration, CommandRegistration, HookKind, HookRegistration,
            Registration, ToolRegistration,
        },
        manifest::Kind,
        strings::{
            REGISTER_TOOL_ENABLED_WHEN_KEY, REGISTER_TOOL_ENABLED_WHEN_TYPE,
            REGISTER_TOOL_ROLE_TYPE, REGISTRATION_UNDECLARED, UNKNOWN_TOOL_ROLE,
        },
    },
    lua::{LuaError, from_lua},
    session_events::ToolRole,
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
    config_key_names: Vec<String>,
    registrations: Mutex<Vec<Registration>>,
    handlers: Arc<Mutex<Handlers>>,
}

impl RegistrationCollector {
    pub(super) fn new(
        kinds: Vec<Kind>,
        config_key_names: Vec<String>,
        handlers: Arc<Mutex<Handlers>>,
    ) -> Self {
        Self {
            kinds,
            config_key_names,
            registrations: Mutex::new(Vec::new()),
            handlers,
        }
    }

    pub(super) fn take_registrations(&self) -> Vec<Registration> {
        std::mem::take(
            &mut *self
                .registrations
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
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
            .unwrap_or_else(std::sync::PoisonError::into_inner)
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
            let options = parse_tool_options(options, &collector.config_key_names)?;
            let key = Arc::new(lua.create_registry_value(handler)?);
            collector
                .handlers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .tools
                .insert(name.clone(), key);
            collector.push(Registration::Tool(ToolRegistration {
                name,
                description,
                input_schema,
                role: options.role,
                enabled_when: options.enabled_when,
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
                .unwrap_or_else(std::sync::PoisonError::into_inner)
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
                .unwrap_or_else(std::sync::PoisonError::into_inner)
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
                .unwrap_or_else(std::sync::PoisonError::into_inner)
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

struct ToolOptions {
    role: ToolRole,
    enabled_when: Map<String, Json>,
}

fn parse_tool_options(
    options: Option<Value>,
    config_key_names: &[String],
) -> mlua::Result<ToolOptions> {
    let (role, enabled_when) =
        match from_lua(options.unwrap_or(Value::Nil)).map_err(|error| lua_error(&error))? {
            Json::Null => (None, None),
            Json::String(role) => (Some(Json::String(role)), None),
            Json::Object(mut fields) => (fields.remove("role"), fields.remove("enabled_when")),
            _ => return Err(role_type_error()),
        };
    Ok(ToolOptions {
        role: parse_tool_role(role)?,
        enabled_when: parse_enabled_when(enabled_when, config_key_names)?,
    })
}

fn parse_tool_role(role: Option<Json>) -> mlua::Result<ToolRole> {
    match role {
        None => Ok(ToolRole::General),
        Some(Json::String(text)) => ToolRole::parse(&text).ok_or_else(|| {
            mlua::Error::RuntimeError(t!(UNKNOWN_TOOL_ROLE, role = text.as_str()).to_string())
        }),
        Some(_) => Err(role_type_error()),
    }
}

fn parse_enabled_when(
    enabled_when: Option<Json>,
    config_key_names: &[String],
) -> mlua::Result<Map<String, Json>> {
    let conditions = match enabled_when {
        None => return Ok(Map::new()),
        Some(Json::Object(conditions)) => conditions,
        Some(_) => {
            return Err(mlua::Error::RuntimeError(
                t!(REGISTER_TOOL_ENABLED_WHEN_TYPE).to_string(),
            ));
        }
    };
    match conditions
        .keys()
        .find(|key| !config_key_names.contains(key))
    {
        None => Ok(conditions),
        Some(key) => Err(mlua::Error::RuntimeError(
            t!(REGISTER_TOOL_ENABLED_WHEN_KEY, key = key.as_str()).to_string(),
        )),
    }
}

fn role_type_error() -> mlua::Error {
    mlua::Error::RuntimeError(t!(REGISTER_TOOL_ROLE_TYPE).to_string())
}

fn lua_error(error: &LuaError) -> mlua::Error {
    mlua::Error::RuntimeError(error.to_string())
}
