use std::path::Path;

use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{
    ExtensionActivationSource, default_secret_env_var, extension_config_key_name,
    parse_extension_manifest, validate_extension_config,
};
use lh_core::bootstrap;
use rust_i18n::t;

use super::{
    queries::{read_manifest_config_values, resolve_configured_secrets, validate_requested_sets},
    resolve::{activation_source_for, read_manifest, workspace_for_scope, write_to_install_scope},
};
use crate::{
    engine::now_ms,
    ext::{
        output::{
            ConfigFieldDisplay, SecretFieldDisplay, extension_source_label, format_config_summary,
            format_config_updated, format_disabled, format_enabled,
        },
        strings::{CONFIG_INVALID_FOR_ENABLE, CONFIG_UNKNOWN_KEY, NOT_INSTALLED},
    },
};

pub(super) async fn run_enable(
    cwd: &Path,
    home: &Path,
    name: &str,
    scope: WriteScope,
    sets: &[(String, String)],
) -> Result<String, String> {
    let install_scope = write_to_install_scope(scope);
    let workspace_root = workspace_for_scope(cwd, install_scope)?;
    let (directory, located_scope, _) =
        bootstrap::locate_extension(&workspace_root, home, name, None)
            .ok_or_else(|| t!(NOT_INSTALLED, name = name, scope = scope.as_str()).to_string())?;
    let manifest_text = read_manifest(&directory)
        .ok_or_else(|| t!(NOT_INSTALLED, name = name, scope = scope.as_str()).to_string())?;
    let manifest = parse_extension_manifest(&manifest_text).map_err(|error| error.to_string())?;

    validate_requested_sets(&manifest, sets)?;

    let user = bootstrap::open_user_database(home);
    let project = bootstrap::open_project_database(&workspace_root);
    let mut writer = bootstrap::open_configuration_writer(
        project.clone(),
        user.clone(),
        crate::startup::frontend_config_keys(),
    )
    .await
    .map_err(|error| error.to_string())?;
    let mut config_values = read_manifest_config_values(&manifest, writer.configuration());
    for (key, value) in sets {
        config_values.insert(key.clone(), value.clone());
    }

    let auth = bootstrap::open_auth_database(home);
    let credentials = bootstrap::open_credential_store(auth);
    let configured_secrets = resolve_configured_secrets(&manifest, &credentials).await;
    let issues = validate_extension_config(
        &manifest.config_keys,
        &manifest.secrets,
        &config_values,
        &configured_secrets,
    );
    if !issues.is_empty() {
        let joined = issues
            .iter()
            .map(|issue| issue.message.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(t!(
            CONFIG_INVALID_FOR_ENABLE,
            name = manifest.name.as_str(),
            issues = joined.as_str()
        )
        .to_string());
    }

    let now = now_ms();
    for (key, value) in sets {
        let full_key = extension_config_key_name(&manifest.name, key);
        writer
            .set(&full_key, value, scope, now)
            .await
            .map_err(|error| error.to_string())?;
    }
    let state_store = bootstrap::open_extension_state_store(&project, &user);
    let source_kind = activation_source_for(&manifest.name, located_scope);
    state_store
        .set(scope, &manifest.name, true, source_kind, now)
        .await
        .map_err(|error| error.to_string())?;
    Ok(format_enabled(&manifest.name, scope))
}

pub(super) async fn run_disable(
    cwd: &Path,
    home: &Path,
    name: &str,
    scope: WriteScope,
) -> Result<String, String> {
    let install_scope = write_to_install_scope(scope);
    let workspace_root = workspace_for_scope(cwd, install_scope)?;
    let located = bootstrap::locate_extension(&workspace_root, home, name, None);
    let source_kind = match located {
        Some((_, located_scope, _)) => activation_source_for(name, located_scope),
        None => {
            if crate::ext::is_official_extension(name) {
                ExtensionActivationSource::Official
            } else if scope == WriteScope::Project {
                ExtensionActivationSource::Project
            } else {
                ExtensionActivationSource::User
            }
        }
    };
    let user = bootstrap::open_user_database(home);
    let project = bootstrap::open_project_database(&workspace_root);
    let state_store = bootstrap::open_extension_state_store(&project, &user);
    state_store
        .set(scope, name, false, source_kind, now_ms())
        .await
        .map_err(|error| error.to_string())?;
    Ok(format_disabled(name, scope))
}

pub(super) async fn run_config(
    cwd: &Path,
    home: &Path,
    name: &str,
    scope: WriteScope,
    sets: &[(String, String)],
    unsets: &[String],
) -> Result<String, String> {
    let install_scope = write_to_install_scope(scope);
    let workspace_root = workspace_for_scope(cwd, install_scope)?;
    let (directory, located_scope, _) =
        bootstrap::locate_extension(&workspace_root, home, name, None)
            .ok_or_else(|| t!(NOT_INSTALLED, name = name, scope = scope.as_str()).to_string())?;
    let manifest_text = read_manifest(&directory)
        .ok_or_else(|| t!(NOT_INSTALLED, name = name, scope = scope.as_str()).to_string())?;
    let manifest = parse_extension_manifest(&manifest_text).map_err(|error| error.to_string())?;

    let user = bootstrap::open_user_database(home);
    let project = bootstrap::open_project_database(&workspace_root);
    let mut writer = bootstrap::open_configuration_writer(
        project.clone(),
        user.clone(),
        crate::startup::frontend_config_keys(),
    )
    .await
    .map_err(|error| error.to_string())?;
    let auth = bootstrap::open_auth_database(home);
    let credentials = bootstrap::open_credential_store(auth);

    if sets.is_empty() && unsets.is_empty() {
        let state_store = bootstrap::open_extension_state_store(&project, &user);
        let read_only =
            lh_core::api::project_state::is_read_only_project_path(&workspace_root, &directory);
        return render_config_summary(
            &manifest,
            &extension_source_label(&manifest.name, located_scope, read_only),
            &state_store,
            writer.configuration(),
            &credentials,
        )
        .await;
    }

    validate_requested_sets(&manifest, sets)?;
    for key in unsets {
        if !manifest.config_keys.iter().any(|decl| decl.name == *key) {
            return Err(t!(
                CONFIG_UNKNOWN_KEY,
                name = manifest.name.as_str(),
                key = key.as_str()
            )
            .to_string());
        }
    }

    let now = now_ms();
    for (key, value) in sets {
        let full_key = extension_config_key_name(&manifest.name, key);
        writer
            .set(&full_key, value, scope, now)
            .await
            .map_err(|error| error.to_string())?;
    }
    for key in unsets {
        let full_key = extension_config_key_name(&manifest.name, key);
        writer
            .reset(&full_key, scope)
            .await
            .map_err(|error| error.to_string())?;
    }

    let state_store = bootstrap::open_extension_state_store(&project, &user);
    let enabled = state_store
        .resolve(&manifest.name)
        .await
        .map_err(|error| error.to_string())?
        .map_or(manifest.default_enabled, |record| record.enabled);
    let warning = if enabled {
        let config_values = read_manifest_config_values(&manifest, writer.configuration());
        let configured_secrets = resolve_configured_secrets(&manifest, &credentials).await;
        let issues = validate_extension_config(
            &manifest.config_keys,
            &manifest.secrets,
            &config_values,
            &configured_secrets,
        );
        if issues.is_empty() {
            None
        } else {
            Some(
                issues
                    .into_iter()
                    .map(|issue| issue.message)
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        }
    } else {
        None
    };
    Ok(format_config_updated(
        &manifest.name,
        scope,
        warning.as_deref(),
    ))
}

async fn render_config_summary(
    manifest: &lh_core::api::extensions::ExtensionManifest,
    source: &str,
    state_store: &lh_core::api::extensions::ExtensionStateStore,
    configuration: &lh_core::api::config::Configuration,
    credentials: &lh_core::api::models::CredentialStore,
) -> Result<String, String> {
    let enabled = state_store
        .resolve(&manifest.name)
        .await
        .map_err(|error| error.to_string())?
        .map_or(manifest.default_enabled, |record| record.enabled);
    let config_values = read_manifest_config_values(manifest, configuration);
    let configured_secrets = resolve_configured_secrets(manifest, credentials).await;
    let issues = validate_extension_config(
        &manifest.config_keys,
        &manifest.secrets,
        &config_values,
        &configured_secrets,
    );
    let field_displays: Vec<ConfigFieldDisplay<'_>> = manifest
        .config_keys
        .iter()
        .map(|decl| {
            let full_key = extension_config_key_name(&manifest.name, &decl.name);
            ConfigFieldDisplay {
                decl,
                value: config_values.get(&decl.name).map_or("", String::as_str),
                source: configuration.source(&full_key),
            }
        })
        .collect();
    let env_vars: Vec<String> = manifest
        .secrets
        .iter()
        .map(|secret| {
            secret
                .env_var
                .clone()
                .unwrap_or_else(|| default_secret_env_var(&manifest.name, &secret.name))
        })
        .collect();
    let secret_displays: Vec<SecretFieldDisplay<'_>> = manifest
        .secrets
        .iter()
        .zip(env_vars.iter())
        .map(|(decl, env_var)| SecretFieldDisplay {
            decl,
            env_var: env_var.as_str(),
            configured: configured_secrets.contains(&decl.name),
        })
        .collect();
    let issue_messages: Vec<String> = issues.into_iter().map(|issue| issue.message).collect();
    Ok(format_config_summary(
        &crate::ext::output::ConfigSummaryDisplay {
            name: &manifest.name,
            enabled,
            needs_config: !issue_messages.is_empty(),
            source,
            fields: &field_displays,
            secrets: &secret_displays,
            issues: &issue_messages,
        },
    ))
}
