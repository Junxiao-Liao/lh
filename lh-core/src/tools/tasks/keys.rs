//! The `bash.background.*` configuration keys, owned beside the registry that
//! reads them. The cap bounds concurrent background tasks in the owning
//! process; excess starts queue in admission order. The stall threshold is the
//! output-idle time after which a prompt-like tail earns an advisory notice.

use rust_i18n::t;

use crate::configuration::{ConfigurationKey, KeyEntry};

use super::strings::{INVALID_CONCURRENCY, INVALID_STALL};

pub const DEFAULT_MAX_CONCURRENT: u32 = 8;
pub const DEFAULT_STALL_SECONDS: u32 = 45;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackgroundMaxConcurrentKey;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackgroundStallSecondsKey;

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

pub fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<BackgroundMaxConcurrentKey>(),
        KeyEntry::of::<BackgroundStallSecondsKey>(),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn the_keys_parse_positive_whole_numbers() {
        assert_eq!(BackgroundMaxConcurrentKey::parse("4").unwrap(), 4);
        assert!(BackgroundMaxConcurrentKey::parse("0").is_none());
        assert!(BackgroundMaxConcurrentKey::parse("many").is_none());
        assert_eq!(BackgroundStallSecondsKey::parse("1").unwrap(), 1);
        assert!(BackgroundStallSecondsKey::parse("-3").is_none());
    }

    #[test]
    fn the_registered_names_match_the_key_constants() {
        let keys = config_keys();
        let names: Vec<&str> = keys.iter().map(|entry| entry.name()).collect();
        assert_eq!(
            names,
            [
                "bash.background.max_concurrent",
                "bash.background.stall_seconds",
            ]
        );
    }
}