//! The `theme` configuration key: a theme name. Any non-empty name is accepted
//! at write time; an unknown or malformed theme falls back visibly at load.

use lh_core::{Configuration, ConfigurationKey};
use rust_i18n::t;

use super::strings::INVALID_NAME;

#[derive(Clone, Copy)]
pub struct ThemeKey;

impl ConfigurationKey for ThemeKey {
    const NAME: &'static str = "theme";
    type Value = String;

    fn parse(text: &str) -> Option<String> {
        let trimmed = text.trim();
        if trimmed.is_empty()
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains("..")
        {
            None
        } else {
            Some(trimmed.to_owned())
        }
    }

    fn default_text() -> Option<&'static str> {
        Some("dark")
    }

    fn invalid_message(value: &str) -> String {
        t!(INVALID_NAME, value = value).to_string()
    }
}

impl ThemeKey {
    pub fn resolve(configuration: &Configuration) -> String {
        configuration
            .resolved_text(Self::NAME)
            .unwrap_or("dark")
            .to_owned()
    }
}