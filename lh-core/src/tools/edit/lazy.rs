use rust_i18n::t;

use crate::{
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::{ModelReference, ThinkingValue},
};

use super::strings::{EDIT_APPLY_EFFORT_INVALID, EDIT_APPLY_MODEL_INVALID};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplyModelKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplyEffortKey;

impl ConfigurationKey for ApplyModelKey {
    const NAME: &'static str = "edit.apply_model";
    type Value = ModelReference;
    fn parse(text: &str) -> Option<ModelReference> {
        ModelReference::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(EDIT_APPLY_MODEL_INVALID, value = value).to_string()
    }
}

impl ConfigurationKey for ApplyEffortKey {
    const NAME: &'static str = "edit.apply_effort";
    type Value = ThinkingValue;
    fn parse(text: &str) -> Option<ThinkingValue> {
        ThinkingValue::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(EDIT_APPLY_EFFORT_INVALID, value = value).to_string()
    }
}

impl ApplyModelKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

impl ApplyEffortKey {
    pub fn resolve(configuration: &Configuration) -> Option<ThinkingValue> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ThinkingValue::parse)
    }
}

pub(super) fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<ApplyModelKey>(),
        KeyEntry::of::<ApplyEffortKey>(),
    ]
}

pub(super) fn merged_content(response: &str) -> Option<String> {
    let trimmed = response.trim();
    if trimmed.is_empty() {
        return None;
    }
    let unfenced = if trimmed.starts_with("```") && trimmed.ends_with("```") {
        match response.split_once('\n') {
            Some((_, rest)) => rest.strip_suffix("```").unwrap_or(rest),
            None => "",
        }
    } else {
        response
    };
    (!unfenced.trim().is_empty()).then(|| unfenced.to_owned())
}
