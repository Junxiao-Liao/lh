use std::collections::{BTreeMap, BTreeSet};

use super::{
    ignored_setting::{IgnoredReason, IgnoredSetting},
    quiet_keys::is_known_without_effect,
    registration::{KeyEntry, KeyFamily, Validation, opaque_extension_entry},
    snapshot::{Configuration, Resolved},
    types::WriteScope,
};

type Rows = [(String, String)];

pub(crate) fn resolve(
    project: &Rows,
    global: &Rows,
    keys: &[KeyEntry],
    families: &[KeyFamily],
) -> Configuration {
    let layers = [(WriteScope::Project, project), (WriteScope::Global, global)];
    let registered = keys.iter().filter_map(|entry| {
        resolve_registered(&layers, entry).map(|value| (entry.name().to_owned(), value))
    });
    let names: BTreeSet<&str> = keys.iter().map(KeyEntry::name).collect();
    let unregistered = layers
        .iter()
        .flat_map(|(_, rows)| rows.iter().map(|(key, _)| key.as_str()))
        .filter(|key| !names.contains(key))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|key| {
            let validates = unregistered_validation(key, families)?;
            readable(&layers, key, validates).map(|value| (key.to_owned(), value))
        });
    let resolved: BTreeMap<String, Resolved> = registered.chain(unregistered).collect();
    let ignored = layers
        .iter()
        .flat_map(|(scope, rows)| {
            rows.iter()
                .filter_map(|(key, stored)| {
                    let reason = ignored_reason(key, stored, keys, families, &resolved)?;
                    Some(IgnoredSetting {
                        scope: *scope,
                        key: key.clone(),
                        stored: stored.clone(),
                        reason,
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect();
    Configuration::new(resolved, ignored)
}

fn resolve_registered(layers: &[(WriteScope, &Rows)], entry: &KeyEntry) -> Option<Resolved> {
    let stored = match entry.strictest_text {
        None => readable(layers, entry.name(), entry.validates),
        Some(strictest) => stored_values(layers, entry.name())
            .next()
            .map(|(scope, text)| Resolved {
                text: if (entry.validates)(text) {
                    text.to_owned()
                } else {
                    strictest.to_owned()
                },
                source: Some(scope),
            }),
    };
    stored.or_else(|| {
        entry.default_text.as_deref().map(|text| Resolved {
            text: text.to_owned(),
            source: None,
        })
    })
}

fn readable(layers: &[(WriteScope, &Rows)], name: &str, validates: Validation) -> Option<Resolved> {
    stored_values(layers, name)
        .find(|(_, text)| validates(text))
        .map(|(scope, text)| Resolved {
            text: text.to_owned(),
            source: Some(scope),
        })
}

fn stored_values<'a>(
    layers: &'a [(WriteScope, &'a Rows)],
    name: &'a str,
) -> impl Iterator<Item = (WriteScope, &'a str)> {
    layers.iter().flat_map(move |(scope, rows)| {
        rows.iter()
            .filter(move |(key, _)| key == name)
            .map(|(_, value)| (*scope, value.as_str()))
    })
}

fn unregistered_validation(key: &str, families: &[KeyFamily]) -> Option<Validation> {
    families
        .iter()
        .find_map(|family| family.match_key(key))
        .map(|(_, field)| field.validates)
        .or_else(|| opaque_extension_entry(key).map(|(validates, _)| validates))
}

fn ignored_reason(
    key: &str,
    stored: &str,
    keys: &[KeyEntry],
    families: &[KeyFamily],
    resolved: &BTreeMap<String, Resolved>,
) -> Option<IgnoredReason> {
    if is_known_without_effect(key) {
        return None;
    }
    let validates = keys
        .iter()
        .find(|entry| entry.name() == key)
        .map(|entry| entry.validates)
        .or_else(|| unregistered_validation(key, families));
    match validates {
        None => Some(IgnoredReason::Unknown),
        Some(validates) if validates(stored) => None,
        Some(_) => Some(IgnoredReason::Unreadable {
            used: resolved
                .get(key)
                .map(|value| value.text.clone())
                .filter(|text| !text.is_empty()),
        }),
    }
}
