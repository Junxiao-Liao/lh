use rust_i18n::t;

use crate::configuration::{Configuration, ConfigurationKey, KeyEntry};

use super::{
    file_rotation::RotationBounds,
    strings::{INVALID_MAX_BYTES, INVALID_MAX_FILES},
};

pub(crate) const DEFAULT_MAX_BYTES: u64 = 1_048_576;
pub(crate) const DEFAULT_MAX_FILES: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DebugLogMaxBytesKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DebugLogMaxFilesKey;

impl ConfigurationKey for DebugLogMaxBytesKey {
    const NAME: &'static str = "debug_log.max_bytes";
    type Value = u64;
    fn parse(text: &str) -> Option<u64> {
        text.trim().parse::<u64>().ok().filter(|value| *value > 0)
    }
    fn default_text() -> Option<&'static str> {
        Some("1048576")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_MAX_BYTES, value = value).to_string()
    }
}

impl ConfigurationKey for DebugLogMaxFilesKey {
    const NAME: &'static str = "debug_log.max_files";
    type Value = u32;
    fn parse(text: &str) -> Option<u32> {
        text.trim().parse::<u32>().ok()
    }
    fn default_text() -> Option<&'static str> {
        Some("4")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_MAX_FILES, value = value).to_string()
    }
}

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<DebugLogMaxBytesKey>(),
        KeyEntry::of::<DebugLogMaxFilesKey>(),
    ]
}

pub(crate) fn resolve_bounds(configuration: &Configuration) -> RotationBounds {
    let max_bytes = configuration
        .resolved_text(DebugLogMaxBytesKey::NAME)
        .and_then(DebugLogMaxBytesKey::parse)
        .unwrap_or(DEFAULT_MAX_BYTES);
    let max_files = configuration
        .resolved_text(DebugLogMaxFilesKey::NAME)
        .and_then(DebugLogMaxFilesKey::parse)
        .unwrap_or(DEFAULT_MAX_FILES);
    RotationBounds {
        max_bytes,
        max_files,
    }
}
