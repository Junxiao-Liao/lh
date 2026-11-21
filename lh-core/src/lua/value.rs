use mlua::{Lua, Value};
use serde_json::{Map, Number, Value as Json};

use super::error::LuaError;

// JSON null crosses as nil; a nil-valued object key is absent on the return trip.
pub fn to_lua(lua: &Lua, value: &Json) -> Result<Value, LuaError> {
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
                return Err(LuaError::Runtime(format!("unsupported number {number}")));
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

pub fn from_lua(value: Value) -> Result<Json, LuaError> {
    Ok(match value {
        Value::Nil => Json::Null,
        Value::Boolean(flag) => Json::Bool(flag),
        Value::Integer(integer) => Json::Number(integer.into()),
        Value::Number(float) => Number::from_f64(float)
            .map(Json::Number)
            .ok_or_else(|| LuaError::Runtime(format!("unsupported number {float}")))?,
        Value::String(text) => Json::String(
            text.to_str()
                .map_err(|_| LuaError::Runtime("a string is not valid UTF-8".to_string()))?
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
                                    LuaError::Runtime("a table key is not valid UTF-8".to_string())
                                })?
                                .to_string(),
                            from_lua(item)?,
                        );
                    }
                    _ => {
                        return Err(LuaError::Runtime(
                            "a table must be an array or a string-keyed object".to_string(),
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
                "a function, thread or userdata cannot cross to the host".to_string(),
            ));
        }
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use mlua::Lua;
    use serde_json::json;

    use super::{from_lua, to_lua};

    #[test]
    fn json_round_trips() {
        let lua = Lua::new();
        let value = json!({
            "name": "explore",
            "count": 3,
            "ratio": 0.5,
            "enabled": true,
            "items": [1, "two", false],
            "nested": {"a": [1, 2]}
        });
        let lua_value = to_lua(&lua, &value).unwrap();
        assert_eq!(from_lua(lua_value).unwrap(), value);
    }

    #[test]
    fn null_crosses_as_nil_and_is_absent_on_return() {
        let lua = Lua::new();
        let value = json!({"present": 1, "absent": null});
        let lua_value = to_lua(&lua, &value).unwrap();
        assert_eq!(from_lua(lua_value).unwrap(), json!({"present": 1}));
        assert_eq!(from_lua(to_lua(&lua, &json!(null)).unwrap()).unwrap(), json!(null));
    }

    #[test]
    fn an_empty_table_is_an_array() {
        let lua = Lua::new();
        let value = to_lua(&lua, &json!([])).unwrap();
        assert_eq!(from_lua(value).unwrap(), json!([]));
    }

    #[test]
    fn a_sparse_table_is_rejected() {
        let lua = Lua::new();
        let value: mlua::Value = lua.load("return {1, nil, 3}").eval().unwrap();
        assert!(from_lua(value).is_err());
    }

    #[test]
    fn mixed_keys_are_rejected() {
        let lua = Lua::new();
        let value: mlua::Value = lua.load("return {[1] = 'a', name = 'b'}").eval().unwrap();
        assert!(from_lua(value).is_err());
    }

    #[test]
    fn a_function_is_rejected() {
        let lua = Lua::new();
        let value: mlua::Value = lua.load("return function() end").eval().unwrap();
        assert!(from_lua(value).is_err());
    }
}