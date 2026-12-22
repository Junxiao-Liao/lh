use std::collections::{BTreeMap, BTreeSet};

use super::{
    registration::{KeyEntry, KeyFamily},
    snapshot::{Configuration, Resolved},
    types::WriteScope,
};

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
                    shadowed_global: (source == Some(WriteScope::Project))
                        .then(|| find(global, entry.name()).map(str::to_owned))
                        .flatten(),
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
                        shadowed_global: (source == Some(WriteScope::Project))
                            .then(|| find(global, name).map(str::to_owned))
                            .flatten(),
                    },
                );
            }
        }
    }
    let mut orphaned = BTreeSet::new();
    for (key, _) in project.iter().chain(global.iter()) {
        if key.starts_with("ext.") && !resolved.contains_key(key.as_str()) {
            orphaned.insert(key.as_str());
        }
    }
    for name in orphaned {
        let value = find(project, name)
            .map(|value| (value, Some(WriteScope::Project)))
            .or_else(|| find(global, name).map(|value| (value, Some(WriteScope::Global))));
        if let Some((text, source)) = value {
            resolved.insert(
                name.to_owned(),
                Resolved {
                    text: text.to_owned(),
                    source,
                    shadowed_global: (source == Some(WriteScope::Project))
                        .then(|| find(global, name).map(str::to_owned))
                        .flatten(),
                },
            );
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
