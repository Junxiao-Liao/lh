use rust_i18n::t;

use crate::configuration::{Configuration, ConfigurationKey, KeyEntry};

use super::{
    ModelReference, ThinkingValue, WireProtocol,
    strings::{INVALID_MODEL, INVALID_PROTOCOL, INVALID_THINKING},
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProtocolKey;

impl ConfigurationKey for ProtocolKey {
    const NAME: &'static str = "protocol";
    type Value = WireProtocol;
    fn parse(text: &str) -> Option<WireProtocol> {
        WireProtocol::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("auto")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_PROTOCOL, value = value).to_string()
    }
}

impl ProtocolKey {
    pub fn resolve(configuration: &Configuration) -> WireProtocol {
        configuration
            .resolved_text(Self::NAME)
            .and_then(WireProtocol::parse)
            .unwrap_or(WireProtocol::Auto)
    }
}

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<ModelKey>(),
        KeyEntry::of::<ThinkingKey>(),
        KeyEntry::of::<ProtocolKey>(),
    ]
}
