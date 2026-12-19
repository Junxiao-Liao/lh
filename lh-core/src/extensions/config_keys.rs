use crate::{
    configuration::KeyEntry,
    extensions::{LoadedExtensions, manifest::ConfigKeyDecl},
};

pub fn extension_config_key_name(extension_name: &str, key_name: &str) -> String {
    format!("ext.{extension_name}.{key_name}")
}

pub fn config_keys(loaded: &LoadedExtensions) -> Vec<KeyEntry> {
    let mut keys = Vec::new();
    for extension in &loaded.extensions {
        for decl in &extension.config_keys {
            let entry = key_entry(&extension.name, decl);
            if !keys
                .iter()
                .any(|existing: &KeyEntry| existing.name() == entry.name())
            {
                keys.push(entry);
            }
        }
    }
    keys
}

type ValidatorFn = fn(&str) -> bool;
type InvalidMessageFn = fn(&str) -> String;

pub fn key_entry(extension_name: &str, decl: &ConfigKeyDecl) -> KeyEntry {
    let full_name = extension_config_key_name(extension_name, &decl.name);
    let (validates, invalid_message): (ValidatorFn, InvalidMessageFn) =
        match decl.value_type.as_str() {
            "bool" | "boolean" => (validate_bool, invalid_bool),
            "integer" | "int" => (validate_integer, invalid_integer),
            "float" | "number" => (validate_float, invalid_float),
            _ => (validate_string, invalid_string),
        };
    KeyEntry::dynamic(full_name, decl.default.clone(), validates, invalid_message)
}

fn validate_string(_text: &str) -> bool {
    true
}

fn invalid_string(value: &str) -> String {
    format!("invalid string value {value}")
}

fn validate_bool(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "true" | "false" | "1" | "0" | "yes" | "no" | "on" | "off"
    )
}

fn invalid_bool(value: &str) -> String {
    format!("invalid boolean value {value}: expected true or false")
}

fn validate_integer(text: &str) -> bool {
    text.trim().parse::<i64>().is_ok()
}

fn invalid_integer(value: &str) -> String {
    format!("invalid integer value {value}")
}

fn validate_float(text: &str) -> bool {
    text.trim()
        .parse::<f64>()
        .is_ok_and(|number| number.is_finite())
}

fn invalid_float(value: &str) -> String {
    format!("invalid number value {value}")
}

pub(crate) fn parse_config_json(value_type: &str, text: &str) -> serde_json::Value {
    match value_type {
        "bool" | "boolean" => serde_json::Value::Bool(matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "true" | "1" | "yes" | "on"
        )),
        "integer" | "int" => text
            .trim()
            .parse::<i64>()
            .map(|number| serde_json::Value::Number(number.into()))
            .unwrap_or_else(|_| serde_json::Value::String(text.to_owned())),
        "float" | "number" => text
            .trim()
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(serde_json::Value::Number)
            .unwrap_or_else(|| serde_json::Value::String(text.to_owned())),
        _ => serde_json::Value::String(text.to_owned()),
    }
}
