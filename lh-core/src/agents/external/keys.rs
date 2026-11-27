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
