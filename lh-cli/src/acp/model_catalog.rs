use std::collections::BTreeMap;

use lh_core::{
    CatalogFetcher, CatalogStore, CredentialStore, ModelEntry, ProviderDeclaration, ProviderSet,
    TimestampMs, infer_thinking, resolve_credential,
};

use crate::models::load_models;

use super::config_options::{ProviderModelChoices, model_display_name};
use super::domain::ConfigChoice;

const CATALOG_STALE_AFTER_MS: i64 = 24 * 60 * 60 * 1000;

pub async fn credential_present(
    declaration: &ProviderDeclaration,
    credentials: &CredentialStore,
) -> bool {
    let stored = credentials
        .get(&declaration.id, declaration.auth.method_name())
        .await
        .ok()
        .flatten();
    let env = declaration
        .auth
        .env_var_name(&declaration.id)
        .and_then(|name| std::env::var(name).ok());
    resolve_credential(&declaration.auth, stored, env).is_some()
}

fn empty_entry(id: &str) -> ModelEntry {
    ModelEntry {
        id: id.to_owned(),
        display_name: None,
        context_window: None,
        output_limit: None,
        thinking_levels: Vec::new(),
        thinking_style: None,
        input_image: None,
        format: None,
    }
}

fn choice(provider_id: &str, entry: &ModelEntry) -> ConfigChoice {
    let reference = format!("{provider_id}/{}", entry.id);
    ConfigChoice {
        name: model_display_name(&reference, entry),
        id: reference,
        description: None,
    }
}

fn ensure_current_model(
    groups: &mut BTreeMap<String, BTreeMap<String, ModelEntry>>,
    current_model: &str,
) {
    if current_model.is_empty() {
        return;
    }
    let present = groups.iter().any(|(provider_id, entries)| {
        entries
            .keys()
            .any(|model_id| format!("{provider_id}/{model_id}") == current_model)
    });
    if present {
        return;
    }
    let (provider_id, model_id) = current_model
        .split_once('/')
        .unwrap_or(("current", current_model));
    groups
        .entry(provider_id.to_owned())
        .or_default()
        .insert(model_id.to_owned(), empty_entry(model_id));
}

pub async fn collect_model_choices(
    current_model: &str,
    providers: &ProviderSet,
    store: &CatalogStore,
    credentials: &CredentialStore,
) -> Vec<ProviderModelChoices> {
    let mut declarations: Vec<ProviderDeclaration> = providers.declarations().cloned().collect();
    declarations.sort_by(|left, right| left.id.cmp(&right.id));
    let mut groups: BTreeMap<String, BTreeMap<String, ModelEntry>> = BTreeMap::new();
    for declaration in declarations {
        if !credential_present(&declaration, credentials).await {
            continue;
        }
        let mut entries = BTreeMap::new();
        for entry in &declaration.models {
            entries.insert(entry.id.clone(), entry.clone());
        }
        if let Ok(Some(cached)) = store.read(&declaration.id).await {
            for entry in cached.entries {
                entries.insert(entry.id.clone(), entry);
            }
        }
        if !entries.is_empty() {
            groups.insert(declaration.id, entries);
        }
    }
    ensure_current_model(&mut groups, current_model);
    let collected: Vec<ProviderModelChoices> = groups
        .into_iter()
        .map(|(provider_id, entries)| ProviderModelChoices {
            choices: entries
                .values()
                .map(|entry| choice(&provider_id, entry))
                .collect(),
            provider_id,
        })
        .collect();
    if collected.is_empty() {
        return vec![ProviderModelChoices {
            provider_id: "default".to_owned(),
            choices: vec![ConfigChoice {
                id: "default".to_owned(),
                name: "default".to_owned(),
                description: None,
            }],
        }];
    }
    collected
}

pub async fn thinking_levels_for_model(
    reference: &str,
    providers: &ProviderSet,
    store: &CatalogStore,
) -> Vec<String> {
    let Some((provider_id, model_id)) = reference.split_once('/') else {
        return infer_thinking(reference, None).0;
    };
    if let Ok(Some(cached)) = store.read(provider_id).await
        && let Some(entry) = cached.entries.iter().find(|entry| entry.id == model_id)
    {
        return entry.thinking_levels.clone();
    }
    if let Some(entry) = providers
        .get(provider_id)
        .and_then(|declaration| declaration.models.iter().find(|entry| entry.id == model_id))
        && !entry.thinking_levels.is_empty()
    {
        return entry.thinking_levels.clone();
    }
    infer_thinking(reference, None).0
}

pub async fn refresh_stale_provider_catalogs(
    fetcher: &CatalogFetcher,
    providers: &ProviderSet,
    store: &CatalogStore,
    credentials: &CredentialStore,
    now: TimestampMs,
) -> bool {
    let mut declarations: Vec<ProviderDeclaration> = providers.declarations().cloned().collect();
    declarations.sort_by(|left, right| left.id.cmp(&right.id));
    let mut changed = false;
    for declaration in declarations {
        if declaration.catalog_url.is_none() || !credential_present(&declaration, credentials).await
        {
            continue;
        }
        let cached = store.read(&declaration.id).await.ok().flatten();
        let needs_refresh = match &cached {
            None => true,
            Some(catalog) => {
                catalog.entries.is_empty()
                    || now.0.saturating_sub(catalog.fetched_at_ms.0) >= CATALOG_STALE_AFTER_MS
            }
        };
        if !needs_refresh {
            continue;
        }
        let previous = cached.map(|catalog| catalog.entries).unwrap_or_default();
        if let Ok(entries) = load_models(fetcher, &declaration, credentials, now).await
            && entries != previous
        {
            changed = true;
        }
    }
    changed
}
