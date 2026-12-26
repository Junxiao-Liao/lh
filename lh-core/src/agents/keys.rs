use rust_i18n::t;

use crate::{
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::{ModelReference, ThinkingValue},
};

use super::strings::{INVALID_BOOLEAN, INVALID_EFFORT, INVALID_MODEL};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsDefaultModelKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsDefaultEffortKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsModelsExploreKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsEffortsExploreKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsModelsGeneralKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsEffortsGeneralKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsGeneralEnabledKey;

impl ConfigurationKey for SubagentsDefaultModelKey {
    const NAME: &'static str = "subagents.default_model";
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

impl ConfigurationKey for SubagentsDefaultEffortKey {
    const NAME: &'static str = "subagents.default_effort";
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

impl ConfigurationKey for SubagentsModelsExploreKey {
    const NAME: &'static str = "subagents.models.explore";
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

impl ConfigurationKey for SubagentsEffortsExploreKey {
    const NAME: &'static str = "subagents.efforts.explore";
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

impl ConfigurationKey for SubagentsModelsGeneralKey {
    const NAME: &'static str = "subagents.models.general";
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

impl ConfigurationKey for SubagentsEffortsGeneralKey {
    const NAME: &'static str = "subagents.efforts.general";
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

impl ConfigurationKey for SubagentsGeneralEnabledKey {
    const NAME: &'static str = "subagents.general.enabled";
    type Value = bool;
    fn parse(text: &str) -> Option<bool> {
        parse_boolean(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("true")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_BOOLEAN, value = value).to_string()
    }
}

impl SubagentsDefaultModelKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

impl SubagentsDefaultEffortKey {
    pub fn resolve(configuration: &Configuration) -> Option<ThinkingValue> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ThinkingValue::parse)
    }
}

impl SubagentsModelsExploreKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

impl SubagentsEffortsExploreKey {
    pub fn resolve(configuration: &Configuration) -> Option<ThinkingValue> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ThinkingValue::parse)
    }
}

impl SubagentsModelsGeneralKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

impl SubagentsEffortsGeneralKey {
    pub fn resolve(configuration: &Configuration) -> Option<ThinkingValue> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ThinkingValue::parse)
    }
}

impl SubagentsGeneralEnabledKey {
    pub fn resolve(configuration: &Configuration) -> bool {
        configuration
            .resolved_text(Self::NAME)
            .and_then(parse_boolean)
            .unwrap_or(true)
    }
}

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<SubagentsDefaultModelKey>(),
        KeyEntry::of::<SubagentsDefaultEffortKey>(),
        KeyEntry::of::<SubagentsModelsExploreKey>(),
        KeyEntry::of::<SubagentsEffortsExploreKey>(),
        KeyEntry::of::<SubagentsModelsGeneralKey>(),
        KeyEntry::of::<SubagentsEffortsGeneralKey>(),
        KeyEntry::of::<SubagentsGeneralEnabledKey>().when_unreadable("false"),
    ]
}

fn parse_boolean(text: &str) -> Option<bool> {
    match text {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}
