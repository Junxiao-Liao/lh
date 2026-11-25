use std::collections::{BTreeMap, BTreeSet};

use super::{
    registration::{KeyEntry, KeyFamily},
    snapshot::{Configuration, Resolved},
    types::WriteScope,
};

/// Resolves each registered key from the project rows, then the global rows,
/// then the key's built-in default. A project row hides the global row
/// entirely; there is no per-field merge. Family keys resolve per full key
/// name from the stored rows, with no default.
pub(crate) fn resolve(
    project: &[(String, String)],
    global: &[(String, String)],
    keys: &[KeyEntry],
    families: &[KeyFamily],
) -> Configuration {
    let mut resolved = BTreeMap::new();
    for entry in keys {
        let value = find(project, entry.name())
            .map(|value| (value, Some(WriteScope::Project)))
            .or_else(|| find(global, entry.name()).map(|value| (value, Some(WriteScope::Global))))
            .or_else(|| entry.default_text.as_deref().map(|text| (text, None)));
        if let Some((text, source)) = value {
            resolved.insert(
                entry.name().to_owned(),
                Resolved {
                    text: text.to_owned(),
                    source,
                },
            );
        }
    }
    for family in families {
        let mut names = BTreeSet::new();
        for (key, _) in project.iter().chain(global.iter()) {
            if family.match_key(key).is_some() {
                names.insert(key.as_str());
            }
        }
        for name in names {
            let value = find(project, name)
                .map(|value| (value, Some(WriteScope::Project)))
                .or_else(|| find(global, name).map(|value| (value, Some(WriteScope::Global))));
            if let Some((text, source)) = value {
                resolved.insert(
                    name.to_owned(),
                    Resolved {
                        text: text.to_owned(),
                        source,
                    },
                );
            }
        }
    }
    Configuration::new(resolved)
}

fn find<'a>(entries: &'a [(String, String)], name: &str) -> Option<&'a str> {
    entries
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::agents::keys::{
        SubagentsDefaultModelKey, SubagentsMaxConcurrentKey, SubagentsModelsExploreKey,
    };
    use crate::tools::approval::{ApprovalMode, ApprovalModeKey};

    fn registered_keys() -> Vec<KeyEntry> {
        let mut keys = crate::agents::keys::config_keys();
        keys.extend(crate::tools::approval::config_keys());
        keys
    }

    #[test]
    fn a_project_value_hides_the_global_value() {
        let configuration = resolve(
            &[("approval.mode".into(), "allow_edits".into())],
            &[("approval.mode".into(), "auto".into())],
            &registered_keys(),
            &[],
        );
        assert_eq!(
            ApprovalModeKey::resolve(&configuration),
            ApprovalMode::AllowEdits
        );
        assert_eq!(
            configuration.source("approval.mode"),
            Some(WriteScope::Project)
        );
    }

    #[test]
    fn a_global_value_hides_the_default() {
        let configuration = resolve(
            &[],
            &[("subagents.max_concurrent".into(), "5".into())],
            &registered_keys(),
            &[],
        );
        assert_eq!(SubagentsMaxConcurrentKey::resolve(&configuration).get(), 5);
        assert_eq!(
            configuration.source("subagents.max_concurrent"),
            Some(WriteScope::Global)
        );
    }

    #[test]
    fn the_built_in_default_applies_without_rows() {
        let configuration = resolve(&[], &[], &registered_keys(), &[]);
        assert_eq!(
            ApprovalModeKey::resolve(&configuration),
            ApprovalMode::Manual
        );
        assert_eq!(configuration.source("approval.mode"), None);
    }

    #[test]
    fn an_unset_model_key_stays_absent() {
        let configuration = resolve(
            &[],
            &[("subagents.default_model".into(), "openrouter/m".into())],
            &registered_keys(),
            &[],
        );
        assert_eq!(
            SubagentsDefaultModelKey::resolve(&configuration)
                .map(|reference| reference.as_str().to_owned()),
            Some("openrouter/m".to_owned())
        );
        assert_eq!(SubagentsModelsExploreKey::resolve(&configuration), None);
    }
}
