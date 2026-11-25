//! The workflow configuration keys: the shared default model and optional
//! default backend override for workflow children. When `workflows.backend` is
//! unset, workflows inherit `subagents.backend`. A per-agent
//! `subagents.models.<agent>` override still wins under `lh`; the parent
//! session model is never an implicit fallback.

use rust_i18n::t;

use crate::{
    agents::BackendName,
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::ModelReference,
};

use super::strings::{INVALID_BACKEND, INVALID_MODEL};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkflowsDefaultModelKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkflowsBackendKey;

impl ConfigurationKey for WorkflowsDefaultModelKey {
    const NAME: &'static str = "workflows.default_model";
    type Value = ModelReference;
    fn parse(text: &str) -> Option<ModelReference> {
        ModelReference::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_MODEL, value = value).to_string()
    }
}

impl ConfigurationKey for WorkflowsBackendKey {
    const NAME: &'static str = "workflows.backend";
    type Value = BackendName;
    fn parse(text: &str) -> Option<BackendName> {
        BackendName::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_BACKEND, value = value).to_string()
    }
}

impl WorkflowsDefaultModelKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

impl WorkflowsBackendKey {
    pub fn resolve(configuration: &Configuration) -> Option<BackendName> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(BackendName::parse)
    }
}

pub fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<WorkflowsBackendKey>(),
        KeyEntry::of::<WorkflowsDefaultModelKey>(),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn the_keys_parse_their_values() {
        assert_eq!(
            WorkflowsDefaultModelKey::parse("openrouter/m")
                .map(|reference| reference.as_str().to_owned()),
            Some("openrouter/m".to_owned())
        );
        assert!(WorkflowsDefaultModelKey::parse("claude").is_none());
        assert_eq!(WorkflowsBackendKey::parse("lh"), Some(BackendName::Lh));
        assert_eq!(
            WorkflowsBackendKey::parse("codex"),
            Some(BackendName::External("codex".to_owned()))
        );
        assert!(WorkflowsBackendKey::parse("bad.name").is_none());
        assert_eq!(WorkflowsBackendKey::resolve(&Configuration::default()), None);
        let keys = config_keys();
        let names: Vec<&str> = keys.iter().map(|entry| entry.name()).collect();
        assert_eq!(names, ["workflows.backend", "workflows.default_model"]);
    }
}