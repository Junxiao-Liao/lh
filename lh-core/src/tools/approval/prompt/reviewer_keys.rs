use rust_i18n::t;

use crate::{
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::{
        ModelReference, ThinkingValue,
        keys::{ModelKey, ThinkingKey},
    },
};

use crate::tools::approval::strings::{INVALID_REVIEWER_EFFORT, INVALID_REVIEWER_MODEL};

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

    pub fn resolve_with_fallback(configuration: &Configuration) -> Option<ModelReference> {
        Self::resolve(configuration).or_else(|| ModelKey::resolve(configuration))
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
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_REVIEWER_EFFORT, value = value).to_string()
    }
}

impl ReviewerEffortKey {
    pub fn configured(configuration: &Configuration) -> Option<ThinkingValue> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ThinkingValue::parse)
    }

    pub fn resolve(configuration: &Configuration) -> ThinkingValue {
        Self::configured(configuration).unwrap_or_else(|| {
            if ReviewerModelKey::resolve(configuration).is_none() {
                ThinkingKey::resolve(configuration)
            } else {
                ThinkingValue::OFF
            }
        })
    }
}

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<ReviewerModelKey>(),
        KeyEntry::of::<ReviewerEffortKey>(),
    ]
}
