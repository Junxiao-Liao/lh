//! Declared host primitives bound as async capability functions. A primitive
//! the manifest does not declare is never bound, so it does not exist in the
//! state. A call sends one request to the active dispatch, which performs it
//! through the effect handler; outside a tool dispatch the slot is empty and
//! the call fails closed.

use std::sync::{Arc, Mutex};

use mlua::{Lua, Value, Variadic};
use rust_i18n::t;
use serde_json::Value as Json;
use tokio::sync::{mpsc, oneshot};

use crate::{
    extensions::{manifest::Primitive, strings::EFFECT_UNAVAILABLE},
    lua::{LuaError, from_lua, to_lua},
};

pub struct EffectRequest {
    pub primitive: String,
    pub arguments: Json,
    pub response: oneshot::Sender<Result<Json, String>>,
}

pub type EffectSlot = Arc<Mutex<Option<mpsc::UnboundedSender<EffectRequest>>>>;

pub fn bind(lua: &Lua, declared: &[Primitive], slot: EffectSlot) -> Result<(), LuaError> {
    for primitive in declared {
        let name = primitive.as_str();
        let bound_name = name.replace('-', "_");
        let slot = Arc::clone(&slot);
        let primitive_name = name.to_string();
        let function = lua.create_async_function(move |lua, args: Variadic<Value>| {
            let slot = Arc::clone(&slot);
            let primitive = primitive_name.clone();
            async move {
                let sender = slot
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clone()
                    .ok_or_else(|| {
                        mlua::Error::RuntimeError(
                            t!(EFFECT_UNAVAILABLE, name = primitive.as_str()).to_string(),
                        )
                    })?;
                let mut arguments = Vec::new();
                for argument in args {
                    arguments.push(from_lua(argument).map_err(lua_error)?);
                }
                let (response_sender, response_receiver) = oneshot::channel();
                sender
                    .send(EffectRequest {
                        primitive,
                        arguments: Json::Array(arguments),
                        response: response_sender,
                    })
                    .map_err(|_| {
                        mlua::Error::RuntimeError("the effect dispatch closed".to_string())
                    })?;
                let response = response_receiver.await.map_err(|_| {
                    mlua::Error::RuntimeError("the effect dispatch closed".to_string())
                })?;
                match response {
                    Ok(value) => to_lua(&lua, &value).map_err(lua_error),
                    Err(message) => Err(mlua::Error::RuntimeError(message)),
                }
            }
        })?;
        lua.globals().set(bound_name.as_str(), function)?;
    }
    Ok(())
}

fn lua_error(error: LuaError) -> mlua::Error {
    mlua::Error::RuntimeError(error.to_string())
}