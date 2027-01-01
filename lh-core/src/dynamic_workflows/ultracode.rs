use rust_i18n::t;

use crate::configuration::{Configuration, ConfigurationKey};
pub use crate::entry_tree::ultracode_words;

use super::strings::INVALID_ULTRACODE_KEYWORD;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UltracodeKeywordKey;

impl ConfigurationKey for UltracodeKeywordKey {
    const NAME: &'static str = "dynamic_workflows.ultracode_keyword";
    type Value = bool;
    fn parse(text: &str) -> Option<bool> {
        match text {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        }
    }
    fn default_text() -> Option<&'static str> {
        Some("on")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_ULTRACODE_KEYWORD, value = value).to_string()
    }
}

impl UltracodeKeywordKey {
    pub fn resolve(configuration: &Configuration) -> bool {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or(true)
    }
}
