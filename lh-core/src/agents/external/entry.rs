//! The external harness entry: a config-declared agent that delegates to
//! another harness over ACP. Pure vocabulary and parsing; the client runner
//! lives beside it.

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
    /// The spawn-grant revision: everything that fixes what the adapter
    /// process runs. Editing the definition invalidates project grants.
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

/// The declared entries under the external backend, in name order. An entry
/// without a command cannot run and stays out of the catalog; its raw keys
/// remain visible in `/config`. The reserved name `lh` is always ignored.
pub fn external_entries(configuration: &Configuration) -> Vec<ExternalEntry> {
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
            Some(ExternalEntry {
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
            })
        })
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn args_and_env_parse_json_text() {
        assert_eq!(
            parse_args(r#"["--acp","-v"]"#).unwrap(),
            vec!["--acp".to_owned(), "-v".to_owned()]
        );
        assert!(parse_args("--acp").is_none());
        assert!(parse_args(r#"[1]"#).is_none());
        assert_eq!(
            parse_env(r#"{"KEY":"value"}"#).unwrap().get("KEY").unwrap(),
            "value"
        );
        assert!(parse_env(r#"{"KEY":1}"#).is_none());
    }

    #[test]
    fn the_digest_covers_the_whole_definition() {
        let entry = ExternalEntry {
            name: "codex".into(),
            description: "codex harness".into(),
            command: "codex-acp".into(),
            args: vec![],
            env: BTreeMap::new(),
        };
        let base = entry.definition_digest();
        let mut changed = entry.clone();
        changed.args.push("--flag".into());
        assert_ne!(base, changed.definition_digest());
        let mut renamed = entry.clone();
        renamed.name = "other".into();
        assert_eq!(base, renamed.definition_digest());
    }
}