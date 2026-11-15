//! The reviewer configuration keys: the model the reviewer uses and its
//! thinking effort. Auto mode requires the model to be configured; in manual
//! mode an unset model defaults to the session model at assembly.

use rust_i18n::t;

use crate::{
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::{ModelReference, ThinkingValue},
};

use super::strings::{INVALID_REVIEWER_EFFORT, INVALID_REVIEWER_MODEL};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewerModelKey;

impl ConfigurationKey for ReviewerModelKey {
    const NAME: &'static str = "approval.reviewer.model";
    type Value = ModelReference;
    fn parse(text: &str) -> Option<ModelReference> {
        ModelReference::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_REVIEWER_MODEL, value = value).to_string()
    }
}

impl ReviewerModelKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewerEffortKey;

impl ConfigurationKey for ReviewerEffortKey {
    const NAME: &'static str = "approval.reviewer.effort";
    type Value = ThinkingValue;
    fn parse(text: &str) -> Option<ThinkingValue> {
        ThinkingValue::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("0")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_REVIEWER_EFFORT, value = value).to_string()
    }
}

impl ReviewerEffortKey {
    pub fn resolve(configuration: &Configuration) -> ThinkingValue {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ThinkingValue::parse)
            .unwrap_or(ThinkingValue::OFF)
    }
}

pub fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<ReviewerModelKey>(),
        KeyEntry::of::<ReviewerEffortKey>(),
    ]
}
