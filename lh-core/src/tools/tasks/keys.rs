use rust_i18n::t;

use crate::configuration::{ConfigurationKey, KeyEntry};

use super::strings::{INVALID_CONCURRENCY, INVALID_STALL};

pub(crate) const DEFAULT_MAX_CONCURRENT: u32 = 8;
pub(crate) const DEFAULT_STALL_SECONDS: u32 = 45;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BackgroundMaxConcurrentKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BackgroundStallSecondsKey;

impl ConfigurationKey for BackgroundMaxConcurrentKey {
    const NAME: &'static str = "bash.background.max_concurrent";
    type Value = u32;
    fn parse(text: &str) -> Option<u32> {
        text.trim().parse::<u32>().ok().filter(|value| *value > 0)
    }
    fn default_text() -> Option<&'static str> {
        Some("8")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_CONCURRENCY, value = value).to_string()
    }
}

impl ConfigurationKey for BackgroundStallSecondsKey {
    const NAME: &'static str = "bash.background.stall_seconds";
    type Value = u32;
    fn parse(text: &str) -> Option<u32> {
        text.trim().parse::<u32>().ok().filter(|value| *value > 0)
    }
    fn default_text() -> Option<&'static str> {
        Some("45")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_STALL, value = value).to_string()
    }
}

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<BackgroundMaxConcurrentKey>(),
        KeyEntry::of::<BackgroundStallSecondsKey>(),
    ]
}
