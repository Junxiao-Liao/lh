use std::collections::BTreeMap;

use super::types::WriteScope;

/// The effective configuration: every registered key resolved from the project
/// rows, the global rows or the built-in default. A source of `None` means the
/// default. Typed reads live with the owning key, not here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Configuration {
    resolved: BTreeMap<String, Resolved>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resolved {
    pub(crate) text: String,
    pub(crate) source: Option<WriteScope>,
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

    /// The resolved keys under a family prefix, in name order, each with its
    /// text and source scope.
    pub fn resolved_under(&self, prefix: &str) -> Vec<(&str, &str, Option<WriteScope>)> {
        self.resolved
            .iter()
            .filter(|(name, _)| name.starts_with(prefix))
            .map(|(name, value)| (name.as_str(), value.text.as_str(), value.source))
            .collect()
    }
}