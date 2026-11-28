use rust_i18n::t;

use crate::{
    agents::BackendName,
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::{ModelReference, ThinkingValue},
};

use super::strings::{INVALID_BACKEND, INVALID_EFFORT, INVALID_MODEL};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkflowsDefaultModelKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkflowsDefaultEffortKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkflowsBackendKey;

impl ConfigurationKey for WorkflowsDefaultModelKey {
    const NAME: &'static str = "dynamic_workflows.default_model";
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

impl ConfigurationKey for WorkflowsDefaultEffortKey {
    const NAME: &'static str = "dynamic_workflows.default_effort";
    type Value = ThinkingValue;
    fn parse(text: &str) -> Option<ThinkingValue> {
        ThinkingValue::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_EFFORT, value = value).to_string()
    }
}

impl ConfigurationKey for WorkflowsBackendKey {
    const NAME: &'static str = "dynamic_workflows.backend";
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

impl WorkflowsDefaultEffortKey {
    pub fn resolve(configuration: &Configuration) -> Option<ThinkingValue> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ThinkingValue::parse)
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
        KeyEntry::of::<WorkflowsDefaultEffortKey>(),
    ]
}
