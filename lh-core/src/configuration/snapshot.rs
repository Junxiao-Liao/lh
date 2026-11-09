use std::collections::BTreeMap;
use std::num::NonZeroU32;

use crate::{provider::ModelReference, tools::approval::ApprovalMode};

use super::{
    key::{ConfigurationKey, DEFAULT_MAX_CONCURRENT},
    types::WriteScope,
    value::ConfigurationValue,
};

/// The effective configuration: every key resolved from the project rows, the
/// global rows or the built-in default. A source of `None` means the default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Configuration {
    values: BTreeMap<ConfigurationKey, ConfigurationValue>,
    sources: BTreeMap<ConfigurationKey, WriteScope>,
}

impl Configuration {
    pub(crate) fn new(
        values: BTreeMap<ConfigurationKey, ConfigurationValue>,
        sources: BTreeMap<ConfigurationKey, WriteScope>,
    ) -> Self {
        Self { values, sources }
    }

    pub fn value(&self, key: ConfigurationKey) -> Option<&ConfigurationValue> {
        self.values.get(&key)
    }

    pub fn source(&self, key: ConfigurationKey) -> Option<WriteScope> {
        self.sources.get(&key).copied()
    }

    pub fn approval_mode(&self) -> ApprovalMode {
        self.values
            .get(&ConfigurationKey::ApprovalMode)
            .and_then(ConfigurationValue::as_mode)
            .unwrap_or_default()
    }

    pub fn general_enabled(&self) -> bool {
        self.values
            .get(&ConfigurationKey::SubagentsGeneralEnabled)
            .and_then(ConfigurationValue::as_boolean)
            .unwrap_or(false)
    }

    pub fn max_concurrent(&self) -> NonZeroU32 {
        self.values
            .get(&ConfigurationKey::SubagentsMaxConcurrent)
            .and_then(ConfigurationValue::as_count)
            .unwrap_or(DEFAULT_MAX_CONCURRENT)
    }

    pub fn model_reference(&self, key: ConfigurationKey) -> Option<&ModelReference> {
        self.values.get(&key).and_then(ConfigurationValue::as_model)
    }
}
