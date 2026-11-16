//! The `keymap.overrides` configuration key: a JSON map of action name to
//! binding text. Validation refuses unknown actions and unparseable bindings;
//! conflicts between bindings are diagnosed when the keymap resolves.

use lh_core::{Configuration, ConfigurationKey};
use rust_i18n::t;

use super::{action::Action, binding, strings::INVALID_OVERRIDES};

#[derive(Clone, Copy)]
pub struct KeymapOverridesKey;

impl ConfigurationKey for KeymapOverridesKey {
    const NAME: &'static str = "keymap.overrides";
    type Value = String;

    fn parse(text: &str) -> Option<String> {
        let value: serde_json::Value = serde_json::from_str(text).ok()?;
        let entries = value.as_object()?;
        for (name, binding_value) in entries {
            Action::from_name(name)?;
            binding::parse(binding_value.as_str()?)?;
        }
        Some(text.to_owned())
    }

    fn default_text() -> Option<&'static str> {
        Some("{}")
    }

    fn invalid_message(value: &str) -> String {
        t!(INVALID_OVERRIDES, value = value).to_string()
    }
}

impl KeymapOverridesKey {
    pub fn resolve(configuration: &Configuration) -> String {
        configuration
            .resolved_text(Self::NAME)
            .unwrap_or("{}")
            .to_owned()
    }
}