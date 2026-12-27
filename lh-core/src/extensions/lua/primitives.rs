use std::sync::{Arc, Mutex};

use mlua::{Lua, Value, Variadic};
use rust_i18n::t;
use serde_json::Value as Json;
use tokio::sync::{mpsc, oneshot};

use crate::{
    extensions::{manifest::Primitive, strings::EFFECT_UNAVAILABLE},
    lua::{LuaError, from_lua, to_lua},
};

pub(super) struct EffectRequest {
    pub primitive: String,
    pub arguments: Json,
    pub response: oneshot::Sender<Result<Json, String>>,
}

pub(super) type EffectSlot = Arc<Mutex<Option<mpsc::UnboundedSender<EffectRequest>>>>;

pub(super) fn bind(
    lua: &Lua,
    declared: &[Primitive],
    has_config: bool,
    slot: EffectSlot,
) -> Result<(), LuaError> {
    for primitive in declared {
        let name = primitive.as_str();
        let bound_name = name.replace('-', "_");
        bind_one(lua, name, &bound_name, Arc::clone(&slot))?;
    }
    if has_config {
        bind_one(lua, "get-config", "get_config", slot)?;
    }
    Ok(())
}

fn bind_one(
    lua: &Lua,
    primitive_name: &str,
    bound_name: &str,
    slot: EffectSlot,
) -> Result<(), LuaError> {
    let primitive_name = primitive_name.to_owned();
    let function = lua.create_async_function(move |lua, args: Variadic<Value>| {
        let slot = Arc::clone(&slot);
        let primitive = primitive_name.clone();
        async move {
            let sender = slot
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
                .ok_or_else(|| {
                    mlua::Error::RuntimeError(
                        t!(EFFECT_UNAVAILABLE, name = primitive.as_str()).to_string(),
                    )
                })?;
            let mut arguments = Vec::new();
            for argument in args {
                arguments.push(from_lua(argument).map_err(|error| lua_error(&error))?);
            }
            let (response_sender, response_receiver) = oneshot::channel();
            sender
                .send(EffectRequest {
                    primitive,
                    arguments: Json::Array(arguments),
                    response: response_sender,
                })
                .map_err(|_| {
                    mlua::Error::RuntimeError(
                        t!(crate::extensions::strings::EFFECT_DISPATCH_CLOSED).to_string(),
                    )
                })?;
            let response = response_receiver.await.map_err(|_| {
                mlua::Error::RuntimeError(
                    t!(crate::extensions::strings::EFFECT_DISPATCH_CLOSED).to_string(),
                )
            })?;
            match response {
                Ok(value) => to_lua(&lua, &value).map_err(|error| lua_error(&error)),
                Err(message) => Err(mlua::Error::RuntimeError(message)),
            }
        }
    })?;
    lua.globals().set(bound_name, function)?;
    Ok(())
}

fn lua_error(error: &LuaError) -> mlua::Error {
    mlua::Error::RuntimeError(error.to_string())
}
