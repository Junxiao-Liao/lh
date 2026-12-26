mod config;
mod queries;
mod resolve;

use std::{io::IsTerminal, path::Path};

use lh_core::{api::extensions::InstallScope, bootstrap};
use rust_i18n::t;

pub(crate) use self::resolve::write_to_install_scope;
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
            format_removed, format_reverted, format_sync_failure, format_synced, format_verified,
        },
        strings::{
            NOT_INSTALLED, PROGRESS_INSTALLING, PROGRESS_OFFICIAL_ITEM, PROGRESS_REMOVING,
            PROGRESS_SYNCING_ALL, PROGRESS_SYNCING_OFFICIAL, PROGRESS_SYNCING_ONE,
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
            let report = result?;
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
                resolved_scope == InstallScope::Project,
            )
            .await
            .map_err(|error| error.to_string())?;
            Ok(format_verified(&report))
        }
        CliCommand::ExtInspect { name, scope } => {
            let workspace_root = workspace_for_scope(cwd, scope.unwrap_or(InstallScope::User))?;
            let user = bootstrap::open_user_database(home);
            let project = bootstrap::open_project_database(&workspace_root);
            let listed = bootstrap::list_extensions(&workspace_root, home, &user, &project)
                .await
                .map_err(|error| error.to_string())?;
            let searched = scope.map_or_else(
                || vec![InstallScope::Project, InstallScope::User],
                |scope| vec![scope],
            );
            let entry = searched
                .iter()
                .find_map(|scope| {
                    listed
                        .iter()
                        .find(|entry| entry.name == name && entry.scope == *scope)
                })
                .ok_or_else(|| {
                    let scopes = searched.iter().map(|scope| scope.as_str());
                    t!(
                        NOT_INSTALLED,
                        name = name.as_str(),
                        scope = scopes.collect::<Vec<_>>().join(", ")
                    )
                    .to_string()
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
    scope: InstallScope,
) -> Result<String, CommandFailure> {
    let workspace_root = workspace_for_scope(cwd, scope)?;
    let user = bootstrap::open_user_database(home);
    let project = bootstrap::open_project_database(&workspace_root);
    let status = crate::cli_ui::CliStatusBar::stderr();
    let active_label = t!(PROGRESS_INSTALLING, source = source).to_string();
    let cancel = cancel_on_interrupt();
    let git_may_ask = show_git_progress(&status, &active_label);
    let installed = bootstrap::install_extension(bootstrap::InstallExtensionRequest {
        workspace_root: &workspace_root,
        home,
        cwd,
        scope,
        raw_source: source,
        user: &user,
        project: &project,
        now: now_ms(),
        git_may_ask,
        cancel: &cancel,
    })
    .await?;
    Ok(format_installed(&installed))
}

fn show_git_progress(status: &crate::cli_ui::CliStatusBar, label: &str) -> bool {
    let git_may_ask = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
    if git_may_ask {
        status.announce_stage(1, 1, label);
    } else {
        status.start_spinner(1, 1, label);
    }
    git_may_ask
}

async fn run_remove(
    cwd: &Path,
    home: &Path,
    target: &str,
    scope: InstallScope,
) -> Result<String, CommandFailure> {
    let workspace_root = workspace_for_scope(cwd, scope)?;
    let user = bootstrap::open_user_database(home);
    let project = bootstrap::open_project_database(&workspace_root);
    let status = crate::cli_ui::CliStatusBar::stderr();
    let active_label = t!(PROGRESS_REMOVING, target = target).to_string();
    let _finish_despite_ctrl_c = cancel_on_interrupt();
    status.start_spinner(1, 1, &active_label);
    let name =
        bootstrap::remove_extension(&workspace_root, home, scope, target, &user, &project).await?;
    Ok(format_removed(&name, scope))
}

async fn run_sync(
    cwd: &Path,
    home: &Path,
    name: Option<&str>,
    scope: InstallScope,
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
    let git_may_ask = show_git_progress(&status, &active_label);
    let outcomes = bootstrap::sync_extensions(bootstrap::SyncExtensionsRequest {
        workspace_root: &workspace_root,
        home,
        scope,
        target_name: name,
        user: &user,
        project: &project,
        now: now_ms(),
        git_may_ask,
        cancel: &cancel,
    })
    .await?;
    drop(status);
    let (mut synced, mut failures) = (Vec::new(), Vec::new());
    for outcome in outcomes {
        match outcome.result {
            Ok(entry) => synced.push(entry),
            Err(error) => failures.push(format_sync_failure(&outcome.name, scope, &error)),
        }
    }
    if failures.is_empty() {
        return Ok(format_synced(&synced, scope));
    }
    Err(CommandFailure::PartlyFailed {
        done: (!synced.is_empty()).then(|| format_synced(&synced, scope)),
        failed: failures.join("\n"),
    })
}
