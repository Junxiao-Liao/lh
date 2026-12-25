use mlua::{Lua, Value};
use rust_i18n::t;
use serde_json::Value as Json;

use super::{
    error::LuaError,
    value::{from_lua, to_lua},
};

const REPLACEMENT_CHARACTER: char = '\u{FFFD}';
const UNICODE_ESCAPE_LENGTH: usize = 5;

pub(crate) fn bind_json(lua: &Lua) -> Result<(), LuaError> {
    let encode = lua.create_function(|_, value: Value| {
        from_lua(value)
            .map(|json| json.to_string())
            .map_err(|error| mlua::Error::RuntimeError(error.to_string()))
    })?;
    let decode = lua.create_function(|lua, text: String| {
        let parsed = decode_json(&text).map_err(|error| {
            mlua::Error::RuntimeError(
                t!(super::strings::INVALID_JSON, error = error.to_string()).to_string(),
            )
        })?;
        to_lua(lua, &parsed).map_err(|error| mlua::Error::RuntimeError(error.to_string()))
    })?;
    let table = lua.create_table()?;
    table.raw_set("encode", encode)?;
    table.raw_set("decode", decode)?;
    lua.globals().raw_set("json", table)?;
    Ok(())
}

fn decode_json(text: &str) -> Result<Json, serde_json::Error> {
    serde_json::from_str(text)
        .or_else(|_| serde_json::from_str(&replace_unpaired_surrogate_escapes(text)))
}

fn replace_unpaired_surrogate_escapes(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after_backslash)) = rest.split_once('\\') {
        output.push_str(before);
        let (escape_length, is_unpaired) = measure_escape(after_backslash);
        let (escape, remaining) = after_backslash
            .split_at_checked(escape_length)
            .unwrap_or((after_backslash, ""));
        if is_unpaired {
            output.push(REPLACEMENT_CHARACTER);
        } else {
            output.push('\\');
            output.push_str(escape);
        }
        rest = remaining;
    }
    output.push_str(rest);
    output
}

fn measure_escape(after_backslash: &str) -> (usize, bool) {
    match unicode_escape(after_backslash) {
        Some(0xD800..=0xDBFF) => {
            let low = after_backslash
                .get(UNICODE_ESCAPE_LENGTH..)
                .and_then(|following| following.strip_prefix('\\'))
                .and_then(unicode_escape);
            if matches!(low, Some(0xDC00..=0xDFFF)) {
                (UNICODE_ESCAPE_LENGTH * 2 + 1, false)
            } else {
                (UNICODE_ESCAPE_LENGTH, true)
            }
        }
        Some(0xDC00..=0xDFFF) => (UNICODE_ESCAPE_LENGTH, true),
        _ => (
            after_backslash.chars().next().map_or(0, char::len_utf8),
            false,
        ),
    }
}

fn unicode_escape(after_backslash: &str) -> Option<u16> {
    let digits = after_backslash
        .strip_prefix('u')?
        .get(..UNICODE_ESCAPE_LENGTH - 1)?;
    u16::from_str_radix(digits, 16).ok()
}
