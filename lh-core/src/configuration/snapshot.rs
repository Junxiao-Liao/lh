use std::collections::BTreeMap;

use super::types::WriteScope;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Configuration {
    resolved: BTreeMap<String, Resolved>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resolved {
    pub(crate) text: String,
    pub(crate) source: Option<WriteScope>,
    pub(crate) shadowed_global: Option<String>,
}

impl Configuration {
    pub(crate) fn new(resolved: BTreeMap<String, Resolved>) -> Self {
        Self { resolved }
    }

    pub fn resolved_text(&self, name: &str) -> Option<&str> {
        self.resolved.get(name).map(|value| value.text.as_str())
    }

    pub fn source(&self, name: &str) -> Option<WriteScope> {
        self.resolved.get(name).and_then(|value| value.source)
    }

    pub fn shadowed_global(&self, name: &str) -> Option<&str> {
        self.resolved.get(name)?.shadowed_global.as_deref()
    }

    pub fn resolved_under(&self, prefix: &str) -> Vec<(&str, &str, Option<WriteScope>)> {
        self.resolved
            .iter()
            .filter(|(name, _)| name.starts_with(prefix))
            .map(|(name, value)| (name.as_str(), value.text.as_str(), value.source))
            .collect()
    }
}
