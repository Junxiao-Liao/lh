use std::ops::RangeInclusive;

use rust_i18n::t;

use crate::{
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::{ModelReference, ThinkingValue},
};

use super::{
    strings::{INVALID_CONCURRENCY, INVALID_EFFORT, INVALID_MODEL},
    ultracode::UltracodeKeywordKey,
};

const CONCURRENT_AGENTS: RangeInclusive<usize> = 1..=100;
const USUAL_CONCURRENT_AGENTS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DynamicWorkflowsDefaultModelKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DynamicWorkflowsDefaultEffortKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DynamicWorkflowsMaxConcurrentAgentsKey;

impl ConfigurationKey for DynamicWorkflowsMaxConcurrentAgentsKey {
    const NAME: &'static str = "dynamic_workflows.max_concurrent_agents";
    type Value = usize;
    fn parse(text: &str) -> Option<usize> {
        text.trim()
            .parse()
            .ok()
            .filter(|number| CONCURRENT_AGENTS.contains(number))
    }
    fn default_text() -> Option<&'static str> {
        Some("8")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_CONCURRENCY, value = value).to_string()
    }
}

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

pub(super) fn max_concurrent_agents(configuration: &Configuration) -> usize {
    configuration
        .resolved_text(DynamicWorkflowsMaxConcurrentAgentsKey::NAME)
        .and_then(DynamicWorkflowsMaxConcurrentAgentsKey::parse)
        .unwrap_or(USUAL_CONCURRENT_AGENTS)
}

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<DynamicWorkflowsDefaultModelKey>(),
        KeyEntry::of::<DynamicWorkflowsDefaultEffortKey>(),
        KeyEntry::of::<DynamicWorkflowsMaxConcurrentAgentsKey>(),
        KeyEntry::of::<UltracodeKeywordKey>().when_unreadable("off"),
    ]
}
