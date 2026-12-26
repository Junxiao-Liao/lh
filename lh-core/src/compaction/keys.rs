use rust_i18n::t;

use super::strings::INVALID_FALLBACK_WINDOW;
use crate::configuration::{Configuration, ConfigurationKey, KeyEntry};

const SMALLEST_WINDOW: u64 = 4096;
const USUAL_WINDOW: u64 = 128_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FallbackContextWindowKey;

impl ConfigurationKey for FallbackContextWindowKey {
    const NAME: &'static str = "compaction.fallback_context_window";
    type Value = u64;
    fn parse(text: &str) -> Option<u64> {
        text.trim()
            .parse()
            .ok()
            .filter(|window| *window >= SMALLEST_WINDOW)
    }
    fn default_text() -> Option<&'static str> {
        Some("128000")
    }
    fn invalid_message(value: &str) -> String {
        t!(
            INVALID_FALLBACK_WINDOW,
            value = value,
            smallest = SMALLEST_WINDOW
        )
        .to_string()
    }
}

impl FallbackContextWindowKey {
    pub(crate) fn resolve(configuration: &Configuration) -> u64 {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or(USUAL_WINDOW)
    }
}

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    vec![KeyEntry::of::<FallbackContextWindowKey>()]
}
