use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::configuration::Configuration;

use super::super::backend::BUILTIN_BACKEND;
use super::keys::EXTERNAL_PREFIX;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalEntry {
    pub name: String,
    pub description: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

impl ExternalEntry {
    pub fn definition_digest(&self) -> String {
        let canonical = serde_json::json!({
            "command": self.command,
            "args": self.args,
            "env": self.env,
        });
        let mut hasher = Sha256::new();
        hasher.update(canonical.to_string().as_bytes());
        hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

pub fn all_external_entries(configuration: &Configuration) -> Vec<(ExternalEntry, bool)> {
    let mut fields: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::new();
    for (key, text, _) in configuration.resolved_under(EXTERNAL_PREFIX) {
        let Some(rest) = key.strip_prefix(EXTERNAL_PREFIX) else {
            continue;
        };
        let Some((name, field)) = rest.split_once('.') else {
            continue;
        };
        if name == BUILTIN_BACKEND {
            continue;
        }
        fields.entry(name).or_default().insert(field, text);
    }
    fields
        .into_iter()
        .filter_map(|(name, entry_fields)| {
            let command = entry_fields.get("command")?.trim();
            if command.is_empty() {
                return None;
            }
            let enabled = !entry_fields
                .get("enabled")
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("false"));
            let entry = ExternalEntry {
                name: name.to_owned(),
                description: entry_fields
                    .get("description")
                    .filter(|text| !text.trim().is_empty())
                    .unwrap_or(&name)
                    .to_string(),
                command: command.to_owned(),
                args: entry_fields
                    .get("args")
                    .and_then(|text| parse_args(text))
                    .unwrap_or_default(),
                env: entry_fields
                    .get("env")
                    .and_then(|text| parse_env(text))
                    .unwrap_or_default(),
            };
            Some((entry, enabled))
        })
        .collect()
}

pub fn external_entries(configuration: &Configuration) -> Vec<ExternalEntry> {
    all_external_entries(configuration)
        .into_iter()
        .filter_map(|(entry, enabled)| enabled.then_some(entry))
        .collect()
}

pub fn external_entry(configuration: &Configuration, name: &str) -> Option<ExternalEntry> {
    external_entries(configuration)
        .into_iter()
        .find(|entry| entry.name == name)
}

pub fn has_external_keys(configuration: &Configuration, name: &str) -> bool {
    let prefix = format!("{EXTERNAL_PREFIX}{name}.");
    !configuration.resolved_under(&prefix).is_empty()
}

pub fn parse_args(text: &str) -> Option<Vec<String>> {
    let value: Vec<String> = serde_json::from_str(text).ok()?;
    Some(value)
}

pub fn parse_env(text: &str) -> Option<BTreeMap<String, String>> {
    let value: BTreeMap<String, String> = serde_json::from_str(text).ok()?;
    Some(value)
}
