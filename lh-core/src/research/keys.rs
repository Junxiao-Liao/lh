use rust_i18n::t;

use crate::{
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::{ModelReference, ThinkingValue},
    session_events::ResearchDepth,
};

use super::strings::{
    INVALID_DEPTH, INVALID_EFFORT, INVALID_MODEL, INVALID_PARALLEL, INVALID_TOOL_LIST,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ResearchToolSelection {
    #[default]
    AllInstalled,
    Selected(Vec<String>),
}

impl ResearchToolSelection {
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
pub struct ResearchSearchToolsKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResearchFetchToolsKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResearchDefaultDepthKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResearchParallelKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResearchModelKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResearchEffortKey;

fn parse_bool(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

impl ConfigurationKey for ResearchSearchToolsKey {
    const NAME: &'static str = "research.search_tools";
    type Value = ResearchToolSelection;
    fn parse(text: &str) -> Option<ResearchToolSelection> {
        ResearchToolSelection::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_TOOL_LIST, key = Self::NAME, value = value).to_string()
    }
}

impl ConfigurationKey for ResearchFetchToolsKey {
    const NAME: &'static str = "research.fetch_tools";
    type Value = ResearchToolSelection;
    fn parse(text: &str) -> Option<ResearchToolSelection> {
        ResearchToolSelection::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_TOOL_LIST, key = Self::NAME, value = value).to_string()
    }
}

impl ConfigurationKey for ResearchDefaultDepthKey {
    const NAME: &'static str = "research.default_depth";
    type Value = ResearchDepth;
    fn parse(text: &str) -> Option<ResearchDepth> {
        ResearchDepth::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("standard")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_DEPTH, value = value).to_string()
    }
}

impl ConfigurationKey for ResearchParallelKey {
    const NAME: &'static str = "research.parallel";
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

impl ConfigurationKey for ResearchModelKey {
    const NAME: &'static str = "research.model";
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

impl ConfigurationKey for ResearchEffortKey {
    const NAME: &'static str = "research.effort";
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

impl ResearchSearchToolsKey {
    pub fn resolve(configuration: &Configuration) -> ResearchToolSelection {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or_default()
    }
}

impl ResearchFetchToolsKey {
    pub fn resolve(configuration: &Configuration) -> ResearchToolSelection {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or_default()
    }
}

impl ResearchDefaultDepthKey {
    pub fn resolve(configuration: &Configuration) -> ResearchDepth {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or(ResearchDepth::Standard)
    }
}

impl ResearchParallelKey {
    pub fn resolve(configuration: &Configuration) -> bool {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or(false)
    }
}

impl ResearchModelKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
    }
}

impl ResearchEffortKey {
    pub fn resolve(configuration: &Configuration) -> Option<ThinkingValue> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
    }
}

pub fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<ResearchSearchToolsKey>(),
        KeyEntry::of::<ResearchFetchToolsKey>(),
        KeyEntry::of::<ResearchDefaultDepthKey>(),
        KeyEntry::of::<ResearchParallelKey>(),
        KeyEntry::of::<ResearchModelKey>(),
        KeyEntry::of::<ResearchEffortKey>(),
    ]
}
