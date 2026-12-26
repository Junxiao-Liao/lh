use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
};

use lh_core::api::extensions::{
    ExtensionManifest, default_secret_env_var, extension_config_key_name,
    extension_secret_provider_id, parse_extension_manifest, validate_config_field_value,
    validate_extension_config,
};
use lh_core::bootstrap;
use rust_i18n::t;

use super::resolve::read_manifest;
use crate::ext::{
    directories_left_out_of_updates,
    output::{ExtensionListStatus, format_listed_with_status},
    strings::CONFIG_UNKNOWN_KEY,
};

pub(super) async fn run_list(cwd: &Path, home: &Path) -> Result<String, String> {
    let workspace_root = lh_core::api::project_state::resolve_workspace_root(cwd)
        .unwrap_or_else(|_| cwd.to_path_buf());
    let user = bootstrap::open_user_database(home);
    let project = bootstrap::open_project_database(&workspace_root);
    let listed = bootstrap::list_extensions(&workspace_root, home, &user, &project)
        .await
        .map_err(|error| error.to_string())?;
    let state_store = bootstrap::open_extension_state_store(&project, &user);
    let state_map = state_store.list_map().await.unwrap_or_default();
    let writer =
        bootstrap::open_configuration_writer(project, user, crate::startup::frontend_config_keys())
            .await
            .map_err(|error| error.to_string())?;
    let configuration = writer.configuration();
    let auth = bootstrap::open_auth_database(home);
    let credentials = bootstrap::open_credential_store(auth);

    let left_out_of_updates = directories_left_out_of_updates(home);
    let mut statuses = HashMap::new();
    for entry in &listed {
        if entry.shadowed_by.is_some() || entry.manifest_error.is_some() {
            continue;
        }
        let Some(manifest_text) = read_manifest(&entry.directory) else {
            continue;
        };
        let Ok(manifest) = parse_extension_manifest(&manifest_text) else {
            continue;
        };
        let enabled = state_map
            .get(&entry.name)
            .map_or(manifest.default_enabled, |record| record.enabled);
        let configured_secrets = resolve_configured_secrets(&manifest, &credentials).await;
        let config_values = read_manifest_config_values(&manifest, configuration);
        let issues = validate_extension_config(
            &manifest.config_keys,
            &manifest.secrets,
            &config_values,
            &configured_secrets,
        );
        statuses.insert(
            entry.name.clone(),
            ExtensionListStatus {
                enabled,
                needs_config: !issues.is_empty(),
                left_out_of_updates: left_out_of_updates.contains(&entry.directory),
            },
        );
    }
    Ok(format_listed_with_status(&listed, &statuses))
}

pub(super) fn validate_requested_sets(
    manifest: &ExtensionManifest,
    sets: &[(String, String)],
) -> Result<(), String> {
    for (key, value) in sets {
        let Some(decl) = manifest.config_keys.iter().find(|decl| decl.name == *key) else {
            return Err(t!(
                CONFIG_UNKNOWN_KEY,
                name = manifest.name.as_str(),
                key = key.as_str()
            )
            .to_string());
        };
        validate_config_field_value(decl, value)?;
    }
    Ok(())
}

pub(super) fn read_manifest_config_values(
    manifest: &ExtensionManifest,
    configuration: &lh_core::api::config::Configuration,
) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for decl in &manifest.config_keys {
        let full_key = extension_config_key_name(&manifest.name, &decl.name);
        if let Some(val) = configuration.resolved_text(&full_key) {
            values.insert(decl.name.clone(), val.to_owned());
        } else if let Some(default) = &decl.default {
            values.insert(decl.name.clone(), default.clone());
        }
    }
    values
}

pub(super) async fn resolve_configured_secrets(
    manifest: &ExtensionManifest,
    credentials: &lh_core::api::models::CredentialStore,
) -> BTreeSet<String> {
    let mut configured = BTreeSet::new();
    let provider_id = extension_secret_provider_id(&manifest.name);
    for secret in &manifest.secrets {
        let stored = matches!(
            credentials.get(&provider_id, &secret.name).await,
            Ok(Some(lh_core::api::models::Credential::ApiKey { .. }))
        );
        let env_var = secret
            .env_var
            .clone()
            .unwrap_or_else(|| default_secret_env_var(&manifest.name, &secret.name));
        let env_set = std::env::var(&env_var).is_ok_and(|value| !value.is_empty());
        if stored || env_set {
            configured.insert(secret.name.clone());
        }
    }
    configured
}
