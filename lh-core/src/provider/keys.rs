//! The provider-owned configuration keys: the default model reference and the
//! canonical thinking value. Session state overrides the model key; thinking is
//! edited through configuration rather than per-session controls.

use rust_i18n::t;

use crate::configuration::{Configuration, ConfigurationKey, KeyEntry};

use super::{
    ModelReference, ThinkingValue,
    strings::{INVALID_MODEL, INVALID_THINKING},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelKey;

impl ConfigurationKey for ModelKey {
    const NAME: &'static str = "model";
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

impl ModelKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThinkingKey;

impl ConfigurationKey for ThinkingKey {
    const NAME: &'static str = "thinking";
    type Value = ThinkingValue;
    fn parse(text: &str) -> Option<ThinkingValue> {
        ThinkingValue::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("0")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_THINKING, value = value).to_string()
    }
}

impl ThinkingKey {
    pub fn resolve(configuration: &Configuration) -> ThinkingValue {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ThinkingValue::parse)
            .unwrap_or(ThinkingValue::OFF)
    }
}

pub fn config_keys() -> Vec<KeyEntry> {
    vec![KeyEntry::of::<ModelKey>(), KeyEntry::of::<ThinkingKey>()]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn the_keys_parse_their_own_values() {
        assert!(ModelKey::parse("openrouter/model").is_some());
        assert!(ModelKey::parse("model").is_none());
        assert_eq!(ThinkingKey::parse("0.5").unwrap().as_f64(), 0.5);
        assert!(ThinkingKey::parse("1.5").is_none());
        assert!(ThinkingKey::parse("high").is_none());
    }

    #[test]
    fn the_registered_names_match_the_key_constants() {
        let keys = config_keys();
        let names: Vec<&str> = keys.iter().map(|entry| entry.name()).collect();
        assert_eq!(names, ["model", "thinking"]);
    }
}
