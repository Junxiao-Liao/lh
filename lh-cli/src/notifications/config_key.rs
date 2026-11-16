//! The `notifications.enabled` configuration key: opt-in, default false.

use lh_core::{Configuration, ConfigurationKey};
use rust_i18n::t;

use super::strings::INVALID_BOOLEAN;

#[derive(Clone, Copy)]
pub struct NotificationsEnabledKey;

impl ConfigurationKey for NotificationsEnabledKey {
    const NAME: &'static str = "notifications.enabled";
    type Value = bool;

    fn parse(text: &str) -> Option<bool> {
        match text {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    fn default_text() -> Option<&'static str> {
        Some("false")
    }

    fn invalid_message(value: &str) -> String {
        t!(INVALID_BOOLEAN, value = value).to_string()
    }
}

impl NotificationsEnabledKey {
    pub fn resolve(configuration: &Configuration) -> bool {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or(false)
    }
}