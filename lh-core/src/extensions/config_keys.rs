use std::collections::{BTreeMap, BTreeSet};

use crate::{
    configuration::{Configuration, KeyEntry},
    extensions::{
        LoadedExtensions,
        manifest::{ConfigKeyDecl, SecretDecl},
    },
};
use rust_i18n::t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigValidationIssue {
    pub key: String,
    pub message: String,
}

pub use crate::configuration::extension_config_key_name;

pub(crate) fn config_keys(loaded: &LoadedExtensions) -> Vec<KeyEntry> {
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

pub(crate) fn key_entry(extension_name: &str, decl: &ConfigKeyDecl) -> KeyEntry {
    let full_name = extension_config_key_name(extension_name, &decl.name);
    let (validates, invalid_message): (ValidatorFn, InvalidMessageFn) =
        match decl.value_type.as_str() {
            "bool" | "boolean" => (validate_bool, invalid_bool),
            "integer" | "int" => (validate_integer, invalid_integer),
            "float" | "number" => (validate_float, invalid_float),
            "url" => (validate_optional_url, invalid_url),
            _ => (validate_string, invalid_string),
        };
    KeyEntry::dynamic(full_name, decl.default.clone(), validates, invalid_message)
}

pub fn validate_config_field_value(decl: &ConfigKeyDecl, value: &str) -> Result<(), String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        if decl.required {
            return Err(t!(
                crate::extensions::strings::CONFIG_REQUIRED_MISSING,
                name = decl.name.as_str()
            )
            .to_string());
        }
        return Ok(());
    }
    match decl.value_type.as_str() {
        "url" => {
            if !is_valid_http_url(trimmed) {
                return Err(invalid_url(trimmed));
            }
        }
        "command" => {
            if trimmed.split_whitespace().next().is_none() {
                return Err(t!(crate::extensions::strings::CONFIG_INVALID_COMMAND).to_string());
            }
        }
        "enum" => {
            if !decl.options.iter().any(|opt| opt == trimmed) {
                let options = decl.options.join(", ");
                return Err(t!(
                    crate::extensions::strings::CONFIG_INVALID_ENUM,
                    value = trimmed,
                    options = options.as_str()
                )
                .to_string());
            }
        }
        "bool" | "boolean" => {
            if !validate_bool(trimmed) {
                return Err(invalid_bool(trimmed));
            }
        }
        "integer" | "int" => {
            let Ok(number) = trimmed.parse::<i64>() else {
                return Err(invalid_integer(trimmed));
            };
            if let Some(min) = decl.min
                && number < min
            {
                return Err(t!(
                    crate::extensions::strings::CONFIG_INTEGER_BELOW_MIN,
                    value = number,
                    min = min
                )
                .to_string());
            }
            if let Some(max) = decl.max
                && number > max
            {
                return Err(t!(
                    crate::extensions::strings::CONFIG_INTEGER_ABOVE_MAX,
                    value = number,
                    max = max
                )
                .to_string());
            }
        }
        "float" | "number" if !validate_float(trimmed) => {
            return Err(invalid_float(trimmed));
        }
        _ => {}
    }
    Ok(())
}

pub fn validate_extension_config(
    config_keys: &[ConfigKeyDecl],
    secrets: &[SecretDecl],
    values: &BTreeMap<String, String>,
    configured_secrets: &BTreeSet<String>,
) -> Vec<ConfigValidationIssue> {
    let mut issues = Vec::new();
    for decl in config_keys {
        let value = values
            .get(&decl.name)
            .map(String::as_str)
            .or(decl.default.as_deref())
            .unwrap_or("");
        if let Err(message) = validate_config_field_value(decl, value) {
            issues.push(ConfigValidationIssue {
                key: decl.name.clone(),
                message,
            });
        }
    }
    for secret in secrets {
        if secret.required && !configured_secrets.contains(&secret.name) {
            issues.push(ConfigValidationIssue {
                key: secret.name.clone(),
                message: t!(
                    crate::extensions::strings::SECRET_REQUIRED_MISSING,
                    name = secret.name.as_str()
                )
                .to_string(),
            });
        }
    }
    issues
}

fn is_valid_http_url(text: &str) -> bool {
    let Ok(parsed) = url::Url::parse(text) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https") && parsed.has_host()
}

fn validate_optional_url(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.is_empty() || is_valid_http_url(trimmed)
}

fn invalid_url(value: &str) -> String {
    t!(
        crate::extensions::strings::CONFIG_INVALID_URL,
        value = value
    )
    .to_string()
}

fn validate_string(_text: &str) -> bool {
    true
}

fn invalid_string(value: &str) -> String {
    t!(
        crate::extensions::strings::CONFIG_INVALID_STRING,
        value = value
    )
    .to_string()
}

fn validate_bool(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "true" | "false" | "1" | "0" | "yes" | "no" | "on" | "off"
    )
}

fn invalid_bool(value: &str) -> String {
    t!(
        crate::extensions::strings::CONFIG_INVALID_BOOL,
        value = value
    )
    .to_string()
}

fn validate_integer(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.is_empty() || trimmed.parse::<i64>().is_ok()
}

fn invalid_integer(value: &str) -> String {
    t!(
        crate::extensions::strings::CONFIG_INVALID_INTEGER,
        value = value
    )
    .to_string()
}

fn validate_float(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.is_empty()
        || trimmed
            .parse::<f64>()
            .is_ok_and(|number| number.is_finite())
}

fn invalid_float(value: &str) -> String {
    t!(
        crate::extensions::strings::CONFIG_INVALID_FLOAT,
        value = value
    )
    .to_string()
}

pub(crate) fn resolve_config_json(
    configuration: Option<&Configuration>,
    extension_name: &str,
    decl: &ConfigKeyDecl,
) -> serde_json::Value {
    let full_name = extension_config_key_name(extension_name, &decl.name);
    configuration
        .and_then(|configuration| configuration.resolved_text(&full_name))
        .or(decl.default.as_deref())
        .map_or(serde_json::Value::Null, |text| {
            parse_config_json(&decl.value_type, text)
        })
}

pub(crate) fn remove_tools_disabled_by_config(
    loaded: &mut LoadedExtensions,
    configuration: &Configuration,
) {
    for extension in &mut loaded.extensions {
        let config_keys = &extension.config_keys;
        let extension_name = extension.name.as_str();
        if let Some(scripted) = &mut extension.scripted {
            scripted.tools.retain(|tool| {
                tool.enabled_when.iter().all(|(key, required)| {
                    config_keys.iter().any(|decl| {
                        decl.name == *key
                            && resolve_config_json(Some(configuration), extension_name, decl)
                                == *required
                    })
                })
            });
        }
    }
}

fn parse_config_json(value_type: &str, text: &str) -> serde_json::Value {
    match value_type {
        "bool" | "boolean" => serde_json::Value::Bool(matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "true" | "1" | "yes" | "on"
        )),
        "integer" | "int" => text.trim().parse::<i64>().map_or_else(
            |_| serde_json::Value::String(text.to_owned()),
            |number| serde_json::Value::Number(number.into()),
        ),
        "float" | "number" => text
            .trim()
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map_or_else(
                || serde_json::Value::String(text.to_owned()),
                serde_json::Value::Number,
            ),
        _ => serde_json::Value::String(text.to_owned()),
    }
}
