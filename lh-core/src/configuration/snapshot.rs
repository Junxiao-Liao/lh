use std::collections::BTreeMap;

use super::{ignored_setting::IgnoredSetting, types::WriteScope};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Configuration {
    resolved: BTreeMap<String, Resolved>,
    ignored: Vec<IgnoredSetting>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resolved {
    pub(crate) text: String,
    pub(crate) source: Option<WriteScope>,
}

impl Configuration {
    pub(crate) fn new(resolved: BTreeMap<String, Resolved>, ignored: Vec<IgnoredSetting>) -> Self {
        Self { resolved, ignored }
    }

    pub fn ignored(&self) -> &[IgnoredSetting] {
        &self.ignored
    }

    pub fn resolved_text(&self, name: &str) -> Option<&str> {
        self.resolved.get(name).map(|value| value.text.as_str())
    }

    pub fn source(&self, name: &str) -> Option<WriteScope> {
        let value = self.resolved.get(name)?;
        value.source
    }

    pub fn resolved_under(&self, prefix: &str) -> Vec<(&str, &str, Option<WriteScope>)> {
        self.resolved
            .iter()
            .filter(|(name, _)| name.starts_with(prefix))
            .map(|(name, value)| (name.as_str(), value.text.as_str(), value.source))
            .collect()
    }
}
