use std::path::Path;

use lh_core::{InstallScope, bootstrap};

use crate::engine::now_ms;

use super::{
    cli_parse::CliCommand,
    format::{format_installed, format_listed, format_removed, format_scaffolded},
};

pub async fn run_cli_command(
    command: CliCommand,
    cwd: &Path,
    home: &Path,
) -> Result<String, String> {
    match command {
        CliCommand::ExtNew { directory, name } => {
            let target = if directory.is_absolute() {
                directory
            } else {
                cwd.join(directory)
            };
            let plan = bootstrap::scaffold_extension(&target, name.as_deref())
                .map_err(|error| error.to_string())?;
            Ok(format_scaffolded(&plan))
        }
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
        CliCommand::Help | CliCommand::ExtHelp | CliCommand::Exec | CliCommand::Tui { .. } => {
            Ok(String::new())
        }
    }
}

fn workspace_for_scope(cwd: &Path, scope: InstallScope) -> Result<std::path::PathBuf, String> {
    match scope {
        InstallScope::Project => {
            let root = lh_core::resolve_workspace_root(cwd).map_err(|error| error.to_string())?;
            lh_core::ensure_state_tree(&root).map_err(|error| error.to_string())?;
            Ok(root)
        }
        InstallScope::User => Ok(lh_core::resolve_workspace_root(cwd)
            .unwrap_or_else(|_| cwd.to_path_buf())),
    }
}
