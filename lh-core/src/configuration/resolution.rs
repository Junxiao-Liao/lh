use std::collections::BTreeMap;

use super::{
    key::ConfigurationKey,
    snapshot::Configuration,
    types::{ConfigurationEntry, WriteScope},
    value::ConfigurationValue,
};

/// Resolves each key from the project rows, then the global rows, then the
/// key's built-in default. A project row hides the global row entirely; there
/// is no per-field merge.
pub(crate) fn resolve(
    project: &[ConfigurationEntry],
    global: &[ConfigurationEntry],
) -> Configuration {
    let mut values = BTreeMap::new();
    let mut sources = BTreeMap::new();
    for key in ConfigurationKey::ALL {
        match (find(project, key), find(global, key)) {
            (Some(value), _) => {
                values.insert(key, value.clone());
                sources.insert(key, WriteScope::Project);
            }
            (None, Some(value)) => {
                values.insert(key, value.clone());
                sources.insert(key, WriteScope::Global);
            }
            (None, None) => {
                if let Some(value) = key.default_value() {
                    values.insert(key, value);
                }
            }
        }
    }
    Configuration::new(values, sources)
}

fn find(entries: &[ConfigurationEntry], key: ConfigurationKey) -> Option<&ConfigurationValue> {
    entries
        .iter()
        .find(|entry| entry.key == key)
        .map(|entry| &entry.value)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::{provider::ModelReference, tools::approval::ApprovalMode};

    fn entry(key: ConfigurationKey, value: ConfigurationValue) -> ConfigurationEntry {
        ConfigurationEntry { key, value }
    }

    #[test]
    fn a_project_value_hides_the_global_value() {
        let configuration = resolve(
            &[entry(
                ConfigurationKey::ApprovalMode,
                ConfigurationValue::Mode(ApprovalMode::AllowEdits),
            )],
            &[entry(
                ConfigurationKey::ApprovalMode,
                ConfigurationValue::Mode(ApprovalMode::Auto),
            )],
        );
        assert_eq!(configuration.approval_mode(), ApprovalMode::AllowEdits);
        assert_eq!(
            configuration.source(ConfigurationKey::ApprovalMode),
            Some(WriteScope::Project)
        );
    }

    #[test]
    fn a_global_value_hides_the_default() {
        let configuration = resolve(
            &[],
            &[entry(
                ConfigurationKey::SubagentsMaxConcurrent,
                ConfigurationValue::Count(std::num::NonZeroU32::new(5).unwrap()),
            )],
        );
        assert_eq!(configuration.max_concurrent().get(), 5);
        assert_eq!(
            configuration.source(ConfigurationKey::SubagentsMaxConcurrent),
            Some(WriteScope::Global)
        );
    }

    #[test]
    fn the_built_in_default_applies_without_rows() {
        let configuration = resolve(&[], &[]);
        assert_eq!(configuration.approval_mode(), ApprovalMode::Manual);
        assert!(!configuration.general_enabled());
        assert_eq!(configuration.max_concurrent().get(), 2);
        assert_eq!(configuration.source(ConfigurationKey::ApprovalMode), None);
    }

    #[test]
    fn an_unset_model_key_stays_absent() {
        let configuration = resolve(
            &[],
            &[entry(
                ConfigurationKey::SubagentsDefaultModel,
                ConfigurationValue::Model(ModelReference::parse("openrouter/m").unwrap()),
            )],
        );
        assert_eq!(
            configuration
                .model_reference(ConfigurationKey::SubagentsDefaultModel)
                .map(ModelReference::as_str),
            Some("openrouter/m")
        );
        assert_eq!(
            configuration.model_reference(ConfigurationKey::SubagentsModelsExplore),
            None
        );
    }
}
