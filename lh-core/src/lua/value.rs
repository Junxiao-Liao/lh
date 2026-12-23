use mlua::{Lua, Value};
use rust_i18n::t;
use serde_json::{Map, Number, Value as Json};

use super::error::LuaError;

pub(crate) fn to_lua(lua: &Lua, value: &Json) -> Result<Value, LuaError> {
    Ok(match value {
        Json::Null => Value::Nil,
        Json::Bool(flag) => Value::Boolean(*flag),
        Json::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Value::Integer(integer)
            } else if let Some(integer) = number.as_u64() {
                Value::Number(integer as f64)
            } else if let Some(float) = number.as_f64() {
                Value::Number(float)
            } else {
                return Err(LuaError::Runtime(
                    t!(
                        super::strings::UNSUPPORTED_NUMBER,
                        number = number.to_string()
                    )
                    .to_string(),
                ));
            }
        }
        Json::String(text) => Value::String(lua.create_string(text)?),
        Json::Array(items) => {
            let table = lua.create_table()?;
            for (index, item) in items.iter().enumerate() {
                table.raw_set(index as i64 + 1, to_lua(lua, item)?)?;
            }
            Value::Table(table)
        }
        Json::Object(fields) => {
            let table = lua.create_table()?;
            for (key, item) in fields {
                table.raw_set(key.as_str(), to_lua(lua, item)?)?;
            }
            Value::Table(table)
        }
    })
}

pub(crate) fn from_lua(value: Value) -> Result<Json, LuaError> {
    Ok(match value {
        Value::Nil => Json::Null,
        Value::Boolean(flag) => Json::Bool(flag),
        Value::Integer(integer) => Json::Number(integer.into()),
        Value::Number(float) => Number::from_f64(float).map(Json::Number).ok_or_else(|| {
            LuaError::Runtime(
                t!(
                    super::strings::UNSUPPORTED_NUMBER,
                    number = float.to_string()
                )
                .to_string(),
            )
        })?,
        Value::String(text) => Json::String(
            text.to_str()
                .map_err(|_| LuaError::Runtime(t!(super::strings::STRING_NOT_UTF8).to_string()))?
                .to_string(),
        ),
        Value::Table(table) => {
            let mut array = Vec::new();
            let mut object = Map::new();
            let mut is_object = false;
            for pair in table.pairs::<Value, Value>() {
                let (key, item) = pair?;
                match key {
                    Value::Integer(index) if !is_object && index == array.len() as i64 + 1 => {
                        array.push(from_lua(item)?);
                    }
                    Value::String(name) if array.is_empty() => {
                        is_object = true;
                        object.insert(
                            name.to_str()
                                .map_err(|_| {
                                    LuaError::Runtime(
                                        t!(super::strings::TABLE_KEY_NOT_UTF8).to_string(),
                                    )
                                })?
                                .to_string(),
                            from_lua(item)?,
                        );
                    }
                    _ => {
                        return Err(LuaError::Runtime(
                            t!(super::strings::TABLE_SHAPE).to_string(),
                        ));
                    }
                }
            }
            if is_object {
                Json::Object(object)
            } else {
                Json::Array(array)
            }
        }
        _ => {
            return Err(LuaError::Runtime(
                t!(super::strings::VALUE_NOT_TRANSPORTABLE).to_string(),
            ));
        }
    })
}
