//! The delegation backend key and the external entry key family. The engine
//! stores validated text; the entry vocabulary lives in `entry.rs`.

use rust_i18n::t;

use crate::configuration::{Configuration, ConfigurationKey, FamilyField, KeyEntry, KeyFamily};

use super::super::backend::{BUILTIN_BACKEND, BackendName};
use super::entry::{parse_args, parse_env};
use super::strings::{INVALID_ARGS, INVALID_BACKEND, INVALID_COMMAND, INVALID_ENV};

pub const EXTERNAL_PREFIX: &str = "subagents.external.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsBackendKey;

impl ConfigurationKey for SubagentsBackendKey {
    const NAME: &'static str = "subagents.backend";
    type Value = BackendName;
    fn parse(text: &str) -> Option<BackendName> {
        BackendName::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        Some(BUILTIN_BACKEND)
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_BACKEND, value = value).to_string()
    }
}

impl SubagentsBackendKey {
    pub fn resolve(configuration: &Configuration) -> BackendName {
        configuration
            .resolved_text(Self::NAME)
            .and_then(BackendName::parse)
            .unwrap_or(BackendName::Lh)
    }
}

const EXTERNAL_FIELDS: &[FamilyField] = &[
    FamilyField {
        suffix: "command",
        validates: |text| !text.trim().is_empty(),
        invalid_message: |value| t!(INVALID_COMMAND, value = value).to_string(),
    },
    FamilyField {
        suffix: "args",
        validates: |text| parse_args(text).is_some(),
        invalid_message: |value| t!(INVALID_ARGS, value = value).to_string(),
    },
    FamilyField {
        suffix: "env",
        validates: |text| parse_env(text).is_some(),
        invalid_message: |value| t!(INVALID_ENV, value = value).to_string(),
    },
    FamilyField {
        suffix: "description",
        validates: |_| true,
        invalid_message: |_| String::new(),
    },
];

const RESERVED_ENTRY_NAMES: &[&str] = &[BUILTIN_BACKEND];

pub fn config_keys() -> Vec<KeyEntry> {
    vec![KeyEntry::of::<SubagentsBackendKey>()]
}

pub fn config_families() -> Vec<KeyFamily> {
    vec![KeyFamily::with_reserved(
        EXTERNAL_PREFIX,
        EXTERNAL_FIELDS,
        RESERVED_ENTRY_NAMES,
    )]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn the_backend_key_parses_builtin_and_entry_names() {
        assert_eq!(SubagentsBackendKey::parse("lh"), Some(BackendName::Lh));
        assert_eq!(
            SubagentsBackendKey::parse("codex"),
            Some(BackendName::External("codex".to_owned()))
        );
        assert!(SubagentsBackendKey::parse("").is_none());
        assert!(SubagentsBackendKey::parse("a.b").is_none());
        assert!(SubagentsBackendKey::parse("a b").is_none());
        assert_eq!(
            SubagentsBackendKey::resolve(&Configuration::default()),
            BackendName::Lh
        );
    }

    #[test]
    fn the_family_matches_only_well_formed_entry_keys() {
        let family = &config_families()[0];
        let (name, field) = family.match_key("subagents.external.codex.command").unwrap();
        assert_eq!(name, "codex");
        assert_eq!(field.suffix, "command");
        assert!(family.match_key("subagents.external.lh.command").is_none());
        assert!(family.match_key("subagents.external.codex").is_none());
        assert!(family.match_key("subagents.external..command").is_none());
        assert!(family.match_key("subagents.external.a.b.command").is_none());
        assert!(family.match_key("subagents.external.a b.command").is_none());
        assert!(family.match_key("subagents.external.codex.unknown").is_none());
        assert!(family.match_key("subagents.backend").is_none());
    }
}