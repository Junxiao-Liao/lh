mod config;
mod queries;
mod resolve;

use std::{io::IsTerminal, path::Path};

use lh_core::bootstrap;
use rust_i18n::t;

use self::{
    config::{run_config, run_disable, run_enable},
    queries::run_list,
    resolve::{list_extension_files, read_manifest, resolve_verify_target, workspace_for_scope},
};
use crate::{
    cli::CliCommand,
    engine::now_ms,
    ext::{
        output::{
            format_copied, format_created, format_diff, format_inspected, format_installed,
            format_removed, format_reverted, format_synced, format_verified,
        },
        strings::{
            NOT_INSTALLED, PROGRESS_INSTALL_FAILED, PROGRESS_INSTALLED, PROGRESS_INSTALLING,
            PROGRESS_OFFICIAL_ITEM, PROGRESS_REMOVE_FAILED, PROGRESS_REMOVED, PROGRESS_REMOVING,
            PROGRESS_SYNC_FAILED, PROGRESS_SYNCED, PROGRESS_SYNCED_OFFICIAL, PROGRESS_SYNCING_ALL,
            PROGRESS_SYNCING_OFFICIAL, PROGRESS_SYNCING_ONE,
        },
    },
};

pub fn try_run_sync_cli_command(
    command: &CliCommand,
    cwd: &Path,
    home: &Path,
) -> Option<Result<String, String>> {
    match command {
        CliCommand::Install { source, scope } => {
            let official_name = crate::ext::official::parse_official_spec(source)?;
            Some((|| {
                let workspace_root = workspace_for_scope(cwd, *scope)?;
                crate::ext::official::install_official(&workspace_root, home, *scope, official_name)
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
            let total = crate::ext::OFFICIAL_EXTENSIONS.len() as u64;
            status.start_items(1, 1, t!(PROGRESS_SYNCING_OFFICIAL).as_ref(), total);
            let result = crate::ext::official::reconcile_official_extensions_with_progress(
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
                crate::ext::official::format_official_sync_summary(&report, styled, true)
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
        CliCommand::ExtMcp(subcommand) => {
            crate::ext::mcp::run_mcp_subcommand(subcommand, cwd, home).await
        }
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
                Some(ext_name) => t!(
                    PROGRESS_SYNCING_ONE,
                    name = ext_name,
                    scope = scope.as_str()
                )
                .to_string(),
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
                resolved_scope == lh_core::api::extensions::InstallScope::Project,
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
