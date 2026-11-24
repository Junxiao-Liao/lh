use rust_i18n::t;

use crate::{
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::ModelReference,
    session_events::ResearchDepth,
};

use super::strings::{INVALID_DEPTH, INVALID_MODEL, INVALID_PARALLEL, INVALID_TOOL_LIST};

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

fn parse_tool_list(text: &str) -> Option<Vec<String>> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(Vec::new());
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
    Some(names)
}

fn parse_bool(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

impl ConfigurationKey for ResearchSearchToolsKey {
    const NAME: &'static str = "research.search_tools";
    type Value = Vec<String>;
    fn parse(text: &str) -> Option<Vec<String>> {
        parse_tool_list(text)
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
    type Value = Vec<String>;
    fn parse(text: &str) -> Option<Vec<String>> {
        parse_tool_list(text)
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

impl ResearchSearchToolsKey {
    pub fn resolve(configuration: &Configuration) -> Vec<String> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(Self::parse)
            .unwrap_or_default()
    }
}

impl ResearchFetchToolsKey {
    pub fn resolve(configuration: &Configuration) -> Vec<String> {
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

pub fn config_keys() -> Vec<KeyEntry> {
    vec![
        KeyEntry::of::<ResearchSearchToolsKey>(),
        KeyEntry::of::<ResearchFetchToolsKey>(),
        KeyEntry::of::<ResearchDefaultDepthKey>(),
        KeyEntry::of::<ResearchParallelKey>(),
        KeyEntry::of::<ResearchModelKey>(),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn research_keys_parse_and_validate() {
        assert_eq!(
            ResearchSearchToolsKey::parse("tavily_search, exa-search, tavily_search"),
            Some(vec!["tavily_search".to_owned(), "exa-search".to_owned()])
        );
        assert_eq!(ResearchSearchToolsKey::parse("bad tool!"), None);
        assert_eq!(ResearchDefaultDepthKey::parse("very_deep"), Some(ResearchDepth::VeryDeep));
        assert_eq!(ResearchDefaultDepthKey::parse("ultra"), None);
        assert_eq!(ResearchParallelKey::parse("true"), Some(true));
        assert_eq!(ResearchParallelKey::parse("maybe"), None);
        assert_eq!(
            ResearchModelKey::parse("openrouter/model").map(|value| value.as_str().to_owned()),
            Some("openrouter/model".to_owned())
        );
        assert!(ResearchModelKey::parse("bare-model").is_none());
    }
}
