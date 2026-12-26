use rust_i18n::t;

use crate::{
    configuration::{
        Configuration, ConfigurationKey, IgnoredSetting, KeyEntry, strings::INVALID_STORAGE_SETTING,
    },
    store::StoragePolicy,
};

const STORAGE_PREFIX: &str = "storage.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageMaxSessionsPerProjectKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageMaxSessionAgeDaysKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageMaxProjectBytesKey;

impl ConfigurationKey for StorageMaxSessionsPerProjectKey {
    const NAME: &'static str = "storage.max_sessions_per_project";
    type Value = u32;
    fn parse(text: &str) -> Option<u32> {
        text.trim().parse::<u32>().ok().filter(|value| *value > 0)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_STORAGE_SETTING, key = Self::NAME, value = value).to_string()
    }
}

impl ConfigurationKey for StorageMaxSessionAgeDaysKey {
    const NAME: &'static str = "storage.max_session_age_days";
    type Value = u32;
    fn parse(text: &str) -> Option<u32> {
        text.trim().parse::<u32>().ok().filter(|value| *value > 0)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_STORAGE_SETTING, key = Self::NAME, value = value).to_string()
    }
}

impl ConfigurationKey for StorageMaxProjectBytesKey {
    const NAME: &'static str = "storage.max_project_bytes";
    type Value = u64;
    fn parse(text: &str) -> Option<u64> {
        text.trim().parse::<u64>().ok().filter(|value| *value > 0)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_STORAGE_SETTING, key = Self::NAME, value = value).to_string()
    }
}

pub(super) fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<StorageMaxSessionsPerProjectKey>(),
        KeyEntry::of::<StorageMaxSessionAgeDaysKey>(),
        KeyEntry::of::<StorageMaxProjectBytesKey>(),
    ]
}

pub fn resolve_storage_policy(
    configuration: &Configuration,
) -> Result<StoragePolicy, IgnoredSetting> {
    let ignored_limit = configuration
        .ignored()
        .iter()
        .find(|setting| setting.key.starts_with(STORAGE_PREFIX));
    if let Some(setting) = ignored_limit {
        return Err(setting.clone());
    }
    Ok(StoragePolicy {
        max_sessions_per_project: configuration
            .resolved_text(StorageMaxSessionsPerProjectKey::NAME)
            .and_then(StorageMaxSessionsPerProjectKey::parse),
        max_session_age_days: configuration
            .resolved_text(StorageMaxSessionAgeDaysKey::NAME)
            .and_then(StorageMaxSessionAgeDaysKey::parse),
        max_project_bytes: configuration
            .resolved_text(StorageMaxProjectBytesKey::NAME)
            .and_then(StorageMaxProjectBytesKey::parse),
    })
}
