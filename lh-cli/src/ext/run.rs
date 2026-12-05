use std::{io::IsTerminal, path::Path};

use lh_core::{InstallScope, bootstrap};

use crate::{cli::CliCommand, engine::now_ms};

use super::output::{
    format_copied, format_created, format_diff, format_installed, format_listed, format_removed,
    format_reverted, format_synced,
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
            let spec = lh_core::StarterExtensionSpec::named(name.clone());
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
            let result = bootstrap::copy_extension(
                &workspace_root,
                home,
                *scope,
                name,
                as_name.as_deref(),
            )
            .map_err(|error| error.to_string())?;
            Ok(format_copied(&result))
        })()),
        CliCommand::ExtSync { official: true, .. } => Some((|| {
            let report = super::official::reconcile_official_extensions(home)?;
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
            let record = bootstrap::install_extension(
                &workspace_root,
                home,
                cwd,
                scope,
                &source,
                &user,
                &project,
                now_ms(),
            )
            .await
            .map_err(|error| error.to_string())?;
            Ok(format_installed(&record))
        }
        CliCommand::List => {
            let workspace_root =
                lh_core::resolve_workspace_root(cwd).unwrap_or_else(|_| cwd.to_path_buf());
            let user = bootstrap::open_user_database(home);
            let project = bootstrap::open_project_database(&workspace_root);
            let listed = bootstrap::list_extensions(&workspace_root, home, &user, &project)
                .await
                .map_err(|error| error.to_string())?;
            Ok(format_listed(&listed))
        }
        CliCommand::Remove { target, scope } => {
            let workspace_root = workspace_for_scope(cwd, scope)?;
            let user = bootstrap::open_user_database(home);
            let project = bootstrap::open_project_database(&workspace_root);
            let name = bootstrap::remove_extension(
                &workspace_root,
                home,
                scope,
                &target,
                &user,
                &project,
            )
            .await
            .map_err(|error| error.to_string())?;
            Ok(format_removed(&name, scope))
        }
        CliCommand::ExtSync { name, scope, .. } => {
            let workspace_root = workspace_for_scope(cwd, scope)?;
            let user = bootstrap::open_user_database(home);
            let project = bootstrap::open_project_database(&workspace_root);
            let entries = bootstrap::sync_extensions(
                &workspace_root,
                home,
                scope,
                name.as_deref(),
                &user,
                &project,
                now_ms(),
            )
            .await
            .map_err(|error| error.to_string())?;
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
        _ => Ok(String::new()),
    }
}

fn workspace_for_scope(cwd: &Path, scope: InstallScope) -> Result<std::path::PathBuf, String> {
    match scope {
        InstallScope::Project => {
            let root = lh_core::resolve_workspace_root(cwd).map_err(|error| error.to_string())?;
            lh_core::ensure_state_tree(&root).map_err(|error| error.to_string())?;
            Ok(root)
        }
        InstallScope::User => {
            Ok(lh_core::resolve_workspace_root(cwd).unwrap_or_else(|_| cwd.to_path_buf()))
        }
    }
}
