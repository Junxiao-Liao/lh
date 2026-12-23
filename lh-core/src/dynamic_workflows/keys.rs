use rust_i18n::t;

use crate::{
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::{ModelReference, ThinkingValue},
};

use super::strings::{INVALID_EFFORT, INVALID_MODEL};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DynamicWorkflowsDefaultModelKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DynamicWorkflowsDefaultEffortKey;

impl ConfigurationKey for DynamicWorkflowsDefaultModelKey {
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

impl ConfigurationKey for DynamicWorkflowsDefaultEffortKey {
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

impl DynamicWorkflowsDefaultModelKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

impl DynamicWorkflowsDefaultEffortKey {
    pub fn resolve(configuration: &Configuration) -> Option<ThinkingValue> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ThinkingValue::parse)
    }
}

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<DynamicWorkflowsDefaultModelKey>(),
        KeyEntry::of::<DynamicWorkflowsDefaultEffortKey>(),
    ]
}
