use std::{io::IsTerminal, path::Path};

use lh_core::{InstallScope, bootstrap};
use rust_i18n::t;

use crate::{cli::CliCommand, engine::now_ms};

use super::{
    output::{
        format_copied, format_created, format_diff, format_inspected, format_installed,
        format_listed, format_removed, format_reverted, format_synced, format_verified,
    },
    strings::NOT_INSTALLED,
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
            let result =
                bootstrap::copy_extension(&workspace_root, home, *scope, name, as_name.as_deref())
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
            let name =
                bootstrap::remove_extension(&workspace_root, home, scope, &target, &user, &project)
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
        .ok_or_else(|| {
            t!(NOT_INSTALLED, name = target, scope = scope.as_str()).to_string()
        })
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
            let root = lh_core::resolve_workspace_root(cwd).map_err(|error| error.to_string())?;
            lh_core::ensure_state_tree(&root).map_err(|error| error.to_string())?;
            Ok(root)
        }
        InstallScope::User => {
            Ok(lh_core::resolve_workspace_root(cwd).unwrap_or_else(|_| cwd.to_path_buf()))
        }
    }
}
