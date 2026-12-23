use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    io::IsTerminal,
    path::Path,
};

use lh_core::bootstrap;
use lh_core::api::config::WriteScope;
use lh_core::api::extensions::{ExtensionActivationSource, ExtensionManifest, InstallScope, default_secret_env_var, extension_config_key_name, extension_secret_provider_id, parse_extension_manifest, validate_config_field_value, validate_extension_config};
use rust_i18n::t;

use crate::{cli::CliCommand, engine::now_ms};

use super::{
    output::{
        ConfigFieldDisplay, ExtensionListStatus, SecretFieldDisplay, format_config_summary,
        format_config_updated, format_copied, format_created, format_diff, format_disabled,
        format_enabled, format_inspected, format_installed, format_listed_with_status,
        format_removed, format_reverted, format_synced, format_verified,
    },
    strings::{
        CONFIG_INVALID_FOR_ENABLE, CONFIG_UNKNOWN_KEY, NOT_INSTALLED, PROGRESS_INSTALL_FAILED,
        PROGRESS_INSTALLED, PROGRESS_INSTALLING, PROGRESS_OFFICIAL_ITEM, PROGRESS_REMOVE_FAILED,
        PROGRESS_REMOVED, PROGRESS_REMOVING, PROGRESS_SYNC_FAILED, PROGRESS_SYNCED,
        PROGRESS_SYNCED_OFFICIAL, PROGRESS_SYNCING_ALL, PROGRESS_SYNCING_OFFICIAL,
        PROGRESS_SYNCING_ONE,
    },
};

pub fn try_run_sync_cli_command(
    command: &CliCommand,
    cwd: &Path,
    home: &Path,
) -> Option<Result<String, String>> {
    match command {
        CliCommand::Install { source, scope } => {
            let official_name = super::official::parse_official_spec(source)?;
            Some((|| {
                let workspace_root = workspace_for_scope(cwd, *scope)?;
                super::official::install_official(&workspace_root, home, *scope, official_name)
            })())
        }
        CliCommand::ExtNew { name, scope } => Some((|| {
            let workspace_root = workspace_for_scope(cwd, *scope)?;
            let spec = lh_core::api::extensions::StarterExtensionSpec::named(name.clone());
            let plan = bootstrap::scaffold_starter_extension(&workspace_root, home, *scope, &spec)
                .map_err(|error| error.to_string())?;
            Ok(format_created(&plan, *scope))
        })()),
        CliCommand::ExtCopy {
            name,
            scope,
            as_name,
        } => Some((|| {
            let workspace_root = workspace_for_scope(cwd, *scope)?;
            let result =
                bootstrap::copy_extension(&workspace_root, home, *scope, name, as_name.as_deref())
                    .map_err(|error| error.to_string())?;
            Ok(format_copied(&result))
        })()),
        CliCommand::ExtSync { official: true, .. } => Some((|| {
            let status = crate::cli_ui::CliStatusBar::stderr();
            let total = super::OFFICIAL_EXTENSIONS.len() as u64;
            status.start_items(1, 1, t!(PROGRESS_SYNCING_OFFICIAL).as_ref(), total);
            let result = super::official::reconcile_official_extensions_with_progress(
                home,
                &mut |current, total_count, name| {
                    let detail = t!(
                        PROGRESS_OFFICIAL_ITEM,
                        current = current.to_string(),
                        total = total_count.to_string(),
                        name = name
                    )
                    .to_string();
                    status.set_item_progress(current as u64, total_count as u64, &detail);
                },
            );
            let report = match result {
                Ok(report) => {
                    status.finish_ok(1, 1, t!(PROGRESS_SYNCED_OFFICIAL).as_ref());
                    report
                }
                Err(error) => {
                    status.finish_err(1, 1, t!(PROGRESS_SYNCING_OFFICIAL).as_ref());
                    return Err(error);
                }
            };
            let styled = crate::cli_ui::colors_enabled(std::io::stdout().is_terminal());
            Ok(
                super::official::format_official_sync_summary(&report, styled, true)
                    .unwrap_or_default(),
            )
        })()),
        CliCommand::ExtDiff { name, scope } => Some((|| {
            let workspace_root = workspace_for_scope(cwd, *scope)?;
            let diff = bootstrap::diff_extension(&workspace_root, home, *scope, name)
                .map_err(|error| error.to_string())?;
            Ok(format_diff(&diff))
        })()),
        _ => None,
    }
}

pub async fn run_cli_command(
    command: CliCommand,
    cwd: &Path,
    home: &Path,
) -> Result<String, String> {
    if let Some(result) = try_run_sync_cli_command(&command, cwd, home) {
        return result;
    }
    match command {
        CliCommand::Install { source, scope } => {
            let workspace_root = workspace_for_scope(cwd, scope)?;
            let user = bootstrap::open_user_database(home);
            let project = bootstrap::open_project_database(&workspace_root);
            let status = crate::cli_ui::CliStatusBar::stderr();
            let active_label = t!(PROGRESS_INSTALLING, source = source.as_str()).to_string();
            status.start_spinner(1, 1, &active_label);
            let record = match bootstrap::install_extension(bootstrap::InstallExtensionRequest {
                workspace_root: &workspace_root,
                home,
                cwd,
                scope,
                raw_source: &source,
                user: &user,
                project: &project,
                now: now_ms(),
            })
            .await
            {
                Ok(record) => {
                    let done_label =
                        t!(PROGRESS_INSTALLED, name = record.extension_name.as_str()).to_string();
                    status.finish_ok(1, 1, &done_label);
                    record
                }
                Err(error) => {
                    let fail_label =
                        t!(PROGRESS_INSTALL_FAILED, source = source.as_str()).to_string();
                    status.finish_err(1, 1, &fail_label);
                    return Err(error.to_string());
                }
            };
            Ok(format_installed(&record))
        }
        CliCommand::List | CliCommand::ExtList => run_list(cwd, home).await,
        CliCommand::ExtEnable { name, scope, sets } => {
            run_enable(cwd, home, &name, scope, &sets).await
        }
        CliCommand::ExtDisable { name, scope } => run_disable(cwd, home, &name, scope).await,
        CliCommand::ExtConfig {
            name,
            scope,
            sets,
            unsets,
        } => run_config(cwd, home, &name, scope, &sets, &unsets).await,
        CliCommand::ExtMcp(subcommand) => super::mcp::run_mcp_subcommand(subcommand, cwd, home).await,
        CliCommand::Remove { target, scope } => {
            let workspace_root = workspace_for_scope(cwd, scope)?;
            let user = bootstrap::open_user_database(home);
            let project = bootstrap::open_project_database(&workspace_root);
            let status = crate::cli_ui::CliStatusBar::stderr();
            let active_label = t!(PROGRESS_REMOVING, target = target.as_str()).to_string();
            status.start_spinner(1, 1, &active_label);
            let name = match bootstrap::remove_extension(
                &workspace_root,
                home,
                scope,
                &target,
                &user,
                &project,
            )
            .await
            {
                Ok(name) => {
                    let done_label = t!(PROGRESS_REMOVED, name = name.as_str()).to_string();
                    status.finish_ok(1, 1, &done_label);
                    name
                }
                Err(error) => {
                    let fail_label =
                        t!(PROGRESS_REMOVE_FAILED, target = target.as_str()).to_string();
                    status.finish_err(1, 1, &fail_label);
                    return Err(error.to_string());
                }
            };
            Ok(format_removed(&name, scope))
        }
        CliCommand::ExtSync { name, scope, .. } => {
            let workspace_root = workspace_for_scope(cwd, scope)?;
            let user = bootstrap::open_user_database(home);
            let project = bootstrap::open_project_database(&workspace_root);
            let status = crate::cli_ui::CliStatusBar::stderr();
            let active_label = match name.as_deref() {
                Some(ext_name) => {
                    t!(PROGRESS_SYNCING_ONE, name = ext_name, scope = scope.as_str()).to_string()
                }
                None => t!(PROGRESS_SYNCING_ALL, scope = scope.as_str()).to_string(),
            };
            status.start_spinner(1, 1, &active_label);
            let entries = match bootstrap::sync_extensions(bootstrap::SyncExtensionsRequest {
                workspace_root: &workspace_root,
                home,
                scope,
                target_name: name.as_deref(),
                user: &user,
                project: &project,
                now: now_ms(),
            })
            .await
            {
                Ok(entries) => {
                    let done_label = t!(
                        PROGRESS_SYNCED,
                        count = entries.len().to_string(),
                        scope = scope.as_str()
                    )
                    .to_string();
                    status.finish_ok(1, 1, &done_label);
                    entries
                }
                Err(error) => {
                    let fail_label = t!(PROGRESS_SYNC_FAILED, scope = scope.as_str()).to_string();
                    status.finish_err(1, 1, &fail_label);
                    return Err(error.to_string());
                }
            };
            Ok(format_synced(&entries, scope))
        }
        CliCommand::ExtRevert { name, scope } => {
            let workspace_root = workspace_for_scope(cwd, scope)?;
            let project = bootstrap::open_project_database(&workspace_root);
            let reverted =
                bootstrap::revert_extension(&workspace_root, home, scope, &name, &project)
                    .await
                    .map_err(|error| error.to_string())?;
            Ok(format_reverted(&reverted, scope))
        }
        CliCommand::ExtVerify { target, scope } => {
            let workspace_root = workspace_for_scope(cwd, scope)?;
            let (directory, resolved_scope) =
                resolve_verify_target(&workspace_root, home, &target, scope)?;
            let report = bootstrap::verify_extension_directory(
                &directory,
                resolved_scope == InstallScope::Project,
            )
            .await
            .map_err(|error| error.to_string())?;
            Ok(format_verified(&report))
        }
        CliCommand::ExtInspect { name, scope } => {
            let workspace_root = workspace_for_scope(cwd, scope)?;
            let user = bootstrap::open_user_database(home);
            let project = bootstrap::open_project_database(&workspace_root);
            let listed = bootstrap::list_extensions(&workspace_root, home, &user, &project)
                .await
                .map_err(|error| error.to_string())?;
            let entry = listed
                .iter()
                .find(|entry| entry.name == name && entry.scope == scope)
                .ok_or_else(|| {
                    t!(NOT_INSTALLED, name = name.as_str(), scope = scope.as_str()).to_string()
                })?;
            Ok(format_inspected(
                entry,
                &list_extension_files(&entry.directory),
                read_manifest(&entry.directory).as_deref(),
            ))
        }
        _ => Ok(String::new()),
    }
}

async fn run_list(cwd: &Path, home: &Path) -> Result<String, String> {
    let workspace_root = lh_core::api::project_state::resolve_workspace_root(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let user = bootstrap::open_user_database(home);
    let project = bootstrap::open_project_database(&workspace_root);
    let listed = bootstrap::list_extensions(&workspace_root, home, &user, &project)
        .await
        .map_err(|error| error.to_string())?;
    let state_store = bootstrap::open_extension_state_store(&project, &user);
    let state_map = state_store.list_map().await.unwrap_or_default();
    let writer = bootstrap::open_configuration_writer(project, user, Vec::new())
        .await
        .map_err(|error| error.to_string())?;
    let configuration = writer.configuration();
    let auth = bootstrap::open_auth_database(home);
    let credentials = bootstrap::open_credential_store(auth);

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
            .map(|record| record.enabled)
            .unwrap_or(manifest.default_enabled);
        let configured_secrets =
            resolve_configured_secrets(&manifest, &credentials).await;
        let config_values = read_manifest_config_values(&manifest, configuration);
        let issues = validate_extension_config(
            &manifest.config_keys,
            &manifest.secrets,
            &config_values,
            &configured_secrets,
        );
        let source_tag = list_source_tag(&entry.name, entry.scope);
        statuses.insert(
            entry.name.clone(),
            ExtensionListStatus {
                enabled,
                needs_config: !issues.is_empty(),
                source_tag,
            },
        );
    }
    Ok(format_listed_with_status(&listed, &statuses))
}

async fn run_enable(
    cwd: &Path,
    home: &Path,
    name: &str,
    scope: WriteScope,
    sets: &[(String, String)],
) -> Result<String, String> {
    let install_scope = write_to_install_scope(scope);
    let workspace_root = workspace_for_scope(cwd, install_scope)?;
    let (directory, located_scope, _) = bootstrap::locate_extension(&workspace_root, home, name, None)
        .ok_or_else(|| t!(NOT_INSTALLED, name = name, scope = scope.as_str()).to_string())?;
    let manifest_text = read_manifest(&directory)
        .ok_or_else(|| t!(NOT_INSTALLED, name = name, scope = scope.as_str()).to_string())?;
    let manifest = parse_extension_manifest(&manifest_text).map_err(|error| error.to_string())?;

    validate_requested_sets(&manifest, sets)?;

    let user = bootstrap::open_user_database(home);
    let project = bootstrap::open_project_database(&workspace_root);
    let mut writer = bootstrap::open_configuration_writer(project.clone(), user.clone(), Vec::new())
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

async fn run_disable(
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
            if super::is_official_extension(name) {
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

async fn run_config(
    cwd: &Path,
    home: &Path,
    name: &str,
    scope: WriteScope,
    sets: &[(String, String)],
    unsets: &[String],
) -> Result<String, String> {
    let install_scope = write_to_install_scope(scope);
    let workspace_root = workspace_for_scope(cwd, install_scope)?;
    let (directory, located_scope, _) = bootstrap::locate_extension(&workspace_root, home, name, None)
        .ok_or_else(|| t!(NOT_INSTALLED, name = name, scope = scope.as_str()).to_string())?;
    let manifest_text = read_manifest(&directory)
        .ok_or_else(|| t!(NOT_INSTALLED, name = name, scope = scope.as_str()).to_string())?;
    let manifest = parse_extension_manifest(&manifest_text).map_err(|error| error.to_string())?;

    let user = bootstrap::open_user_database(home);
    let project = bootstrap::open_project_database(&workspace_root);
    let mut writer = bootstrap::open_configuration_writer(project.clone(), user.clone(), Vec::new())
        .await
        .map_err(|error| error.to_string())?;
    let auth = bootstrap::open_auth_database(home);
    let credentials = bootstrap::open_credential_store(auth);

    if sets.is_empty() && unsets.is_empty() {
        let state_store = bootstrap::open_extension_state_store(&project, &user);
        let enabled = state_store
            .resolve(&manifest.name)
            .await
            .map_err(|error| error.to_string())?
            .map(|record| record.enabled)
            .unwrap_or(manifest.default_enabled);
        let configuration = writer.configuration();
        let config_values = read_manifest_config_values(&manifest, configuration);
        let configured_secrets = resolve_configured_secrets(&manifest, &credentials).await;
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
                    value: config_values
                        .get(&decl.name)
                        .map(String::as_str)
                        .unwrap_or(""),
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
        return Ok(format_config_summary(
            &manifest.name,
            enabled,
            !issue_messages.is_empty(),
            list_source_tag(&manifest.name, located_scope),
            &field_displays,
            &secret_displays,
            &issue_messages,
        ));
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
        .map(|record| record.enabled)
        .unwrap_or(manifest.default_enabled);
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

fn validate_requested_sets(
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

fn read_manifest_config_values(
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

async fn resolve_configured_secrets(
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

fn activation_source_for(name: &str, scope: InstallScope) -> ExtensionActivationSource {
    if scope == InstallScope::Project {
        ExtensionActivationSource::Project
    } else if super::is_official_extension(name) {
        ExtensionActivationSource::Official
    } else {
        ExtensionActivationSource::User
    }
}

fn list_source_tag(name: &str, scope: InstallScope) -> &'static str {
    if scope == InstallScope::Project {
        "project-ro"
    } else if super::is_official_extension(name) {
        "official"
    } else {
        "user"
    }
}

fn write_to_install_scope(scope: WriteScope) -> InstallScope {
    match scope {
        WriteScope::Project => InstallScope::Project,
        WriteScope::Global => InstallScope::User,
    }
}

fn resolve_verify_target(
    workspace_root: &Path,
    home: &Path,
    target: &str,
    scope: InstallScope,
) -> Result<(std::path::PathBuf, InstallScope), String> {
    let path = Path::new(target);
    if path.is_dir() {
        return Ok((path.to_path_buf(), scope));
    }
    bootstrap::locate_extension(workspace_root, home, target, Some(scope))
        .map(|(directory, resolved_scope, _)| (directory, resolved_scope))
        .ok_or_else(|| t!(NOT_INSTALLED, name = target, scope = scope.as_str()).to_string())
}

fn list_extension_files(directory: &Path) -> Vec<String> {
    let mut files = Vec::new();
    collect_extension_files(directory, directory, &mut files);
    files.sort();
    files
}

fn collect_extension_files(root: &Path, directory: &Path, files: &mut Vec<String>) {
    if files.len() >= 200 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_extension_files(root, &path, files);
        } else if kind.is_file()
            && let Ok(relative) = path.strip_prefix(root)
        {
            files.push(relative.to_string_lossy().into_owned());
        }
    }
}

fn read_manifest(directory: &Path) -> Option<String> {
    std::fs::read_to_string(directory.join("extension.toml")).ok()
}

fn workspace_for_scope(cwd: &Path, scope: InstallScope) -> Result<std::path::PathBuf, String> {
    match scope {
        InstallScope::Project => {
            let root = lh_core::api::project_state::resolve_workspace_root(cwd).map_err(|error| error.to_string())?;
            lh_core::api::project_state::ensure_state_tree(&root).map_err(|error| error.to_string())?;
            Ok(root)
        }
        InstallScope::User => {
            Ok(lh_core::api::project_state::resolve_workspace_root(cwd).unwrap_or_else(|_| cwd.to_path_buf()))
        }
    }
}
