use std::num::NonZeroU32;

use rust_i18n::t;

use crate::provider::ModelReference;

use super::{
    registration::{ConfigurationKey, KeyEntry},
    snapshot::Configuration,
    strings::{INVALID_BOOLEAN, INVALID_COUNT, INVALID_MODEL},
};

pub(crate) const DEFAULT_MAX_CONCURRENT: NonZeroU32 = match NonZeroU32::new(2) {
    Some(value) => value,
    None => panic!("the default subagent concurrency cap must be non-zero"),
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsDefaultModelKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsModelsExploreKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsModelsGeneralKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsGeneralEnabledKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SubagentsMaxConcurrentKey;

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

impl ConfigurationKey for SubagentsGeneralEnabledKey {
    const NAME: &'static str = "subagents.general.enabled";
    type Value = bool;
    fn parse(text: &str) -> Option<bool> {
        parse_boolean(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("false")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_BOOLEAN, value = value).to_string()
    }
}

impl ConfigurationKey for SubagentsMaxConcurrentKey {
    const NAME: &'static str = "subagents.max_concurrent";
    type Value = NonZeroU32;
    fn parse(text: &str) -> Option<NonZeroU32> {
        parse_count(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("2")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_COUNT, value = value).to_string()
    }
}

impl SubagentsDefaultModelKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

impl SubagentsModelsExploreKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

impl SubagentsModelsGeneralKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

impl SubagentsGeneralEnabledKey {
    pub fn resolve(configuration: &Configuration) -> bool {
        configuration
            .resolved_text(Self::NAME)
            .and_then(parse_boolean)
            .unwrap_or(false)
    }
}

impl SubagentsMaxConcurrentKey {
    pub fn resolve(configuration: &Configuration) -> NonZeroU32 {
        configuration
            .resolved_text(Self::NAME)
            .and_then(parse_count)
            .unwrap_or(DEFAULT_MAX_CONCURRENT)
    }
}

/// The subagent keys stay with the configuration engine until the agents
/// module takes ownership.
pub fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<SubagentsDefaultModelKey>(),
        KeyEntry::of::<SubagentsModelsExploreKey>(),
        KeyEntry::of::<SubagentsModelsGeneralKey>(),
        KeyEntry::of::<SubagentsGeneralEnabledKey>(),
        KeyEntry::of::<SubagentsMaxConcurrentKey>(),
    ]
}

fn parse_boolean(text: &str) -> Option<bool> {
    match text {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn parse_count(text: &str) -> Option<NonZeroU32> {
    text.parse::<u32>().ok().and_then(NonZeroU32::new)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn every_subagent_key_parses_its_own_values() {
        assert_eq!(
            SubagentsDefaultModelKey::parse("openrouter/m")
                .map(|reference| reference.as_str().to_owned()),
            Some("openrouter/m".to_owned())
        );
        assert!(SubagentsDefaultModelKey::parse("claude").is_none());
        assert_eq!(SubagentsMaxConcurrentKey::parse("4").unwrap().get(), 4);
        assert!(SubagentsMaxConcurrentKey::parse("0").is_none());
        assert_eq!(SubagentsGeneralEnabledKey::parse("true"), Some(true));
        assert!(SubagentsGeneralEnabledKey::parse("yes").is_none());
    }

    #[test]
    fn the_registered_names_match_the_key_constants() {
        let names: Vec<&str> = config_keys().iter().map(|entry| entry.name()).collect();
        assert_eq!(
            names,
            [
                "subagents.default_model",
                "subagents.models.explore",
                "subagents.models.general",
                "subagents.general.enabled",
                "subagents.max_concurrent",
            ]
        );
    }
}
