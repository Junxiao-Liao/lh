use rust_i18n::t;

use crate::{
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::{ModelReference, ThinkingValue},
    session_events::DeepResearchDepth,
};

use super::strings::{
    INVALID_DEPTH, INVALID_EFFORT, INVALID_MODEL, INVALID_PARALLEL, INVALID_TOOL_LIST,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum DeepResearchToolSelection {
    #[default]
    AllInstalled,
    Selected(Vec<String>),
}

impl DeepResearchToolSelection {
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        match trimmed {
            "" | "*" => return Some(Self::AllInstalled),
            "none" => return Some(Self::Selected(Vec::new())),
            _ => {}
        }
        let mut names = Vec::new();
        for raw in trimmed.split(',') {
            let name = raw.trim();
            let valid = !name.is_empty()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
            if !valid {
                return None;
            }
            if !names.iter().any(|existing| existing == name) {
                names.push(name.to_owned());
            }
        }
        Some(Self::Selected(names))
    }

    pub fn into_names(self, installed: impl FnOnce() -> Vec<String>) -> Vec<String> {
        match self {
            Self::AllInstalled => installed(),
            Self::Selected(names) => names,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeepResearchSearchToolsKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeepResearchFetchToolsKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeepResearchDefaultDepthKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeepResearchParallelKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeepResearchModelKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeepResearchEffortKey;

fn parse_bool(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

impl ConfigurationKey for DeepResearchSearchToolsKey {
    const NAME: &'static str = "deep_research.search_tools";
    type Value = DeepResearchToolSelection;
    fn parse(text: &str) -> Option<DeepResearchToolSelection> {
        DeepResearchToolSelection::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_TOOL_LIST, key = Self::NAME, value = value).to_string()
    }
}

impl ConfigurationKey for DeepResearchFetchToolsKey {
    const NAME: &'static str = "deep_research.fetch_tools";
    type Value = DeepResearchToolSelection;
    fn parse(text: &str) -> Option<DeepResearchToolSelection> {
        DeepResearchToolSelection::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_TOOL_LIST, key = Self::NAME, value = value).to_string()
    }
}

impl ConfigurationKey for DeepResearchDefaultDepthKey {
    const NAME: &'static str = "deep_research.default_depth";
    type Value = DeepResearchDepth;
    fn parse(text: &str) -> Option<DeepResearchDepth> {
        DeepResearchDepth::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("standard")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_DEPTH, value = value).to_string()
    }
}

impl ConfigurationKey for DeepResearchParallelKey {
    const NAME: &'static str = "deep_research.parallel";
    type Value = bool;
    fn parse(text: &str) -> Option<bool> {
        parse_bool(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("false")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_PARALLEL, value = value).to_string()
    }
}

impl ConfigurationKey for DeepResearchModelKey {
    const NAME: &'static str = "deep_research.model";
    type Value = ModelReference;
    fn parse(text: &str) -> Option<ModelReference> {
        ModelReference::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_MODEL, value = value).to_string()
    }
}

impl ConfigurationKey for DeepResearchEffortKey {
    const NAME: &'static str = "deep_research.effort";
    type Value = ThinkingValue;
    fn parse(text: &str) -> Option<ThinkingValue> {
        ThinkingValue::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_EFFORT, value = value).to_string()
    }
}

impl DeepResearchSearchToolsKey {
    pub fn resolve(configuration: &Configuration) -> DeepResearchToolSelection {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or_default()
    }
}

impl DeepResearchFetchToolsKey {
    pub fn resolve(configuration: &Configuration) -> DeepResearchToolSelection {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or_default()
    }
}

impl DeepResearchDefaultDepthKey {
    pub fn resolve(configuration: &Configuration) -> DeepResearchDepth {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or(DeepResearchDepth::Standard)
    }
}

impl DeepResearchParallelKey {
    pub fn resolve(configuration: &Configuration) -> bool {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or(false)
    }
}

impl DeepResearchModelKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
    }
}

impl DeepResearchEffortKey {
    pub fn resolve(configuration: &Configuration) -> Option<ThinkingValue> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
    }
}

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<DeepResearchSearchToolsKey>(),
        KeyEntry::of::<DeepResearchFetchToolsKey>(),
        KeyEntry::of::<DeepResearchDefaultDepthKey>(),
        KeyEntry::of::<DeepResearchParallelKey>(),
        KeyEntry::of::<DeepResearchModelKey>(),
        KeyEntry::of::<DeepResearchEffortKey>(),
    ]
}
