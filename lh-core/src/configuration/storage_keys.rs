use rust_i18n::t;

use crate::{
    configuration::{
        Configuration, ConfigurationKey, KeyEntry, strings::INVALID_STORAGE_SETTING,
    },
    store::{
        DEFAULT_MAX_DEEP_RESEARCH_RUNS_PER_PROJECT, DEFAULT_MAX_PROJECT_BYTES,
        DEFAULT_MAX_SESSION_AGE_DAYS, DEFAULT_MAX_SESSIONS_PER_PROJECT, StoragePolicy,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageMaxSessionsPerProjectKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageMaxSessionAgeDaysKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageMaxDeepResearchRunsPerProjectKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageMaxProjectBytesKey;

impl ConfigurationKey for StorageMaxSessionsPerProjectKey {
    const NAME: &'static str = "storage.max_sessions_per_project";
    type Value = u32;
    fn parse(text: &str) -> Option<u32> {
        text.trim().parse::<u32>().ok().filter(|value| *value > 0)
    }
    fn default_text() -> Option<&'static str> {
        Some("100")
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
        Some("90")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_STORAGE_SETTING, key = Self::NAME, value = value).to_string()
    }
}

impl ConfigurationKey for StorageMaxDeepResearchRunsPerProjectKey {
    const NAME: &'static str = "storage.max_deep_research_runs_per_project";
    type Value = u32;
    fn parse(text: &str) -> Option<u32> {
        text.trim().parse::<u32>().ok().filter(|value| *value > 0)
    }
    fn default_text() -> Option<&'static str> {
        Some("20")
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
        Some("536870912")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_STORAGE_SETTING, key = Self::NAME, value = value).to_string()
    }
}

pub fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<StorageMaxSessionsPerProjectKey>(),
        KeyEntry::of::<StorageMaxSessionAgeDaysKey>(),
        KeyEntry::of::<StorageMaxDeepResearchRunsPerProjectKey>(),
        KeyEntry::of::<StorageMaxProjectBytesKey>(),
    ]
}

pub fn resolve_storage_policy(configuration: &Configuration) -> StoragePolicy {
    let max_sessions_per_project = configuration
        .resolved_text(StorageMaxSessionsPerProjectKey::NAME)
        .and_then(StorageMaxSessionsPerProjectKey::parse)
        .unwrap_or(DEFAULT_MAX_SESSIONS_PER_PROJECT);
    let max_session_age_days = configuration
        .resolved_text(StorageMaxSessionAgeDaysKey::NAME)
        .and_then(StorageMaxSessionAgeDaysKey::parse)
        .unwrap_or(DEFAULT_MAX_SESSION_AGE_DAYS);
    let max_deep_research_runs_per_project = configuration
        .resolved_text(StorageMaxDeepResearchRunsPerProjectKey::NAME)
        .and_then(StorageMaxDeepResearchRunsPerProjectKey::parse)
        .unwrap_or(DEFAULT_MAX_DEEP_RESEARCH_RUNS_PER_PROJECT);
    let max_project_bytes = configuration
        .resolved_text(StorageMaxProjectBytesKey::NAME)
        .and_then(StorageMaxProjectBytesKey::parse)
        .unwrap_or(DEFAULT_MAX_PROJECT_BYTES);
    StoragePolicy {
        max_sessions_per_project,
        max_session_age_days,
        max_deep_research_runs_per_project,
        max_project_bytes,
    }
}
