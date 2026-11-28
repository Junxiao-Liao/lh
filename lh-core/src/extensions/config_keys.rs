use crate::{
    agents::external::keys::field_key_entry,
    configuration::KeyEntry,
    extensions::{
        LoadedExtensions,
        manifest::{AcpAgentDeclaration, ConfigKeyDecl},
    },
};

pub fn extension_config_key_name(extension_name: &str, key_name: &str) -> String {
    format!("ext.{extension_name}.{key_name}")
}

pub fn config_keys(loaded: &LoadedExtensions) -> Vec<KeyEntry> {
    let mut keys = Vec::new();
    for extension in &loaded.extensions {
        for decl in &extension.config_keys {
            let entry = key_entry(&extension.name, decl);
            if !keys.iter().any(|existing: &KeyEntry| existing.name() == entry.name()) {
                keys.push(entry);
            }
        }
        if let Some(acp_agent) = &extension.acp_agent {
            for entry in acp_agent_keys(extension.description.as_deref(), acp_agent) {
                if !keys.iter().any(|existing: &KeyEntry| existing.name() == entry.name()) {
                    keys.push(entry);
                }
            }
        }
    }
    keys
}

fn acp_agent_keys(
    extension_description: Option<&str>,
    decl: &AcpAgentDeclaration,
) -> Vec<KeyEntry> {
    let enabled_default = if decl.default_enabled { "true" } else { "false" }.to_owned();
    let args_default = serde_json::to_string(&decl.args).unwrap_or_else(|_| "[]".to_owned());
    let env_default = if decl.env.is_empty() {
        "{}".to_owned()
    } else {
        serde_json::to_string(&decl.env).unwrap_or_else(|_| "{}".to_owned())
    };
    let description_default = decl
        .description
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .or_else(|| extension_description.filter(|text| !text.trim().is_empty()))
        .map(str::to_owned);
    [
        ("enabled", Some(enabled_default)),
        ("command", Some(decl.command.clone())),
        ("args", Some(args_default)),
        ("env", Some(env_default)),
        ("description", description_default),
    ]
    .into_iter()
    .filter_map(|(suffix, default)| field_key_entry(&decl.name, suffix, default))
    .collect()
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
