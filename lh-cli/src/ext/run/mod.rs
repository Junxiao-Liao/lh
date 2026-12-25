mod config;
mod queries;
mod resolve;

use std::{io::IsTerminal, path::Path};

use lh_core::{api::extensions::InstallError, bootstrap};
use rust_i18n::t;

use self::{
    config::{run_config, run_disable, run_enable},
    queries::run_list,
    resolve::{list_extension_files, read_manifest, resolve_verify_target, workspace_for_scope},
};
use crate::{
    cli::CliCommand,
    command_failure::CommandFailure,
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
    interrupt::cancel_on_interrupt,
};

pub fn try_run_sync_cli_command(
    command: &CliCommand,
    cwd: &Path,
    home: &Path,
) -> Option<Result<String, CommandFailure>> {
    match command {
        CliCommand::Install { source, scope } => {
            let official_name = crate::ext::official::parse_official_spec(source)?;
            Some((|| {
                let workspace_root = workspace_for_scope(cwd, *scope)?;
                crate::ext::official::install_official(
                    &workspace_root,
                    home,
                    *scope,
                    official_name,
                    &cancel_on_interrupt(),
                )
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
            let cancel = cancel_on_interrupt();
            let status = crate::cli_ui::CliStatusBar::stderr();
            let total = crate::ext::OFFICIAL_EXTENSIONS.len() as u64;
            status.start_items(1, 1, t!(PROGRESS_SYNCING_OFFICIAL).as_ref(), total);
            let result = crate::ext::official::reconcile_official_extensions_with_progress(
                home,
                &cancel,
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
                Err(failure) => {
                    if !failure.is_interrupted() {
                        status.finish_err(1, 1, t!(PROGRESS_SYNCING_OFFICIAL).as_ref());
                    }
                    return Err(failure);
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
) -> Result<String, CommandFailure> {
    if let Some(result) = try_run_sync_cli_command(&command, cwd, home) {
        return result;
    }
    match command {
        CliCommand::Install { source, scope } => run_install(cwd, home, &source, scope).await,
        CliCommand::List | CliCommand::ExtList => Ok(run_list(cwd, home).await?),
        CliCommand::ExtEnable { name, scope, sets } => {
            Ok(run_enable(cwd, home, &name, scope, &sets).await?)
        }
        CliCommand::ExtDisable { name, scope } => Ok(run_disable(cwd, home, &name, scope).await?),
        CliCommand::ExtConfig {
            name,
            scope,
            sets,
            unsets,
        } => Ok(run_config(cwd, home, &name, scope, &sets, &unsets).await?),
        CliCommand::ExtMcp(subcommand) => {
            Ok(crate::ext::mcp::run_mcp_subcommand(subcommand, cwd, home).await?)
        }
        CliCommand::Remove { target, scope } => run_remove(cwd, home, &target, scope).await,
        CliCommand::ExtSync { name, scope, .. } => {
            run_sync(cwd, home, name.as_deref(), scope).await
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

async fn run_install(
    cwd: &Path,
    home: &Path,
    source: &str,
    scope: lh_core::api::extensions::InstallScope,
) -> Result<String, CommandFailure> {
    let workspace_root = workspace_for_scope(cwd, scope)?;
    let user = bootstrap::open_user_database(home);
    let project = bootstrap::open_project_database(&workspace_root);
    let status = crate::cli_ui::CliStatusBar::stderr();
    let active_label = t!(PROGRESS_INSTALLING, source = source).to_string();
    let cancel = cancel_on_interrupt();
    status.start_spinner(1, 1, &active_label);
    let record = match bootstrap::install_extension(bootstrap::InstallExtensionRequest {
        workspace_root: &workspace_root,
        home,
        cwd,
        scope,
        raw_source: source,
        user: &user,
        project: &project,
        now: now_ms(),
        cancel: &cancel,
    })
    .await
    {
        Ok(record) => {
            let done_label =
                t!(PROGRESS_INSTALLED, name = record.extension_name.as_str()).to_string();
            status.finish_ok(1, 1, &done_label);
            record
        }
        Err(InstallError::Interrupted) => return Err(InstallError::Interrupted.into()),
        Err(error) => {
            let fail_label = t!(PROGRESS_INSTALL_FAILED, source = source).to_string();
            status.finish_err(1, 1, &fail_label);
            return Err(error.into());
        }
    };
    Ok(format_installed(&record))
}

async fn run_remove(
    cwd: &Path,
    home: &Path,
    target: &str,
    scope: lh_core::api::extensions::InstallScope,
) -> Result<String, CommandFailure> {
    let workspace_root = workspace_for_scope(cwd, scope)?;
    let user = bootstrap::open_user_database(home);
    let project = bootstrap::open_project_database(&workspace_root);
    let status = crate::cli_ui::CliStatusBar::stderr();
    let active_label = t!(PROGRESS_REMOVING, target = target).to_string();
    let _finish_despite_ctrl_c = cancel_on_interrupt();
    status.start_spinner(1, 1, &active_label);
    let name =
        match bootstrap::remove_extension(&workspace_root, home, scope, target, &user, &project)
            .await
        {
            Ok(name) => {
                let done_label = t!(PROGRESS_REMOVED, name = name.as_str()).to_string();
                status.finish_ok(1, 1, &done_label);
                name
            }
            Err(error) => {
                let fail_label = t!(PROGRESS_REMOVE_FAILED, target = target).to_string();
                status.finish_err(1, 1, &fail_label);
                return Err(error.into());
            }
        };
    Ok(format_removed(&name, scope))
}

async fn run_sync(
    cwd: &Path,
    home: &Path,
    name: Option<&str>,
    scope: lh_core::api::extensions::InstallScope,
) -> Result<String, CommandFailure> {
    let workspace_root = workspace_for_scope(cwd, scope)?;
    let user = bootstrap::open_user_database(home);
    let project = bootstrap::open_project_database(&workspace_root);
    let status = crate::cli_ui::CliStatusBar::stderr();
    let active_label = match name {
        Some(ext_name) => t!(
            PROGRESS_SYNCING_ONE,
            name = ext_name,
            scope = scope.as_str()
        )
        .to_string(),
        None => t!(PROGRESS_SYNCING_ALL, scope = scope.as_str()).to_string(),
    };
    let cancel = cancel_on_interrupt();
    status.start_spinner(1, 1, &active_label);
    let entries = match bootstrap::sync_extensions(bootstrap::SyncExtensionsRequest {
        workspace_root: &workspace_root,
        home,
        scope,
        target_name: name,
        user: &user,
        project: &project,
        now: now_ms(),
        cancel: &cancel,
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
        Err(InstallError::Interrupted) => return Err(InstallError::Interrupted.into()),
        Err(error) => {
            let fail_label = t!(PROGRESS_SYNC_FAILED, scope = scope.as_str()).to_string();
            status.finish_err(1, 1, &fail_label);
            return Err(error.into());
        }
    };
    Ok(format_synced(&entries, scope))
}
