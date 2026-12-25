use std::{io::IsTerminal, path::Path};

use lh_core::{
    api::{
        project_state::{resolve_workspace_root, user_state_roots},
        storage::{
            PruneOptions, StoragePolicy, prune_storage, resolve_storage_policy, storage_status,
        },
    },
    bootstrap,
};
use rust_i18n::t;

use crate::{cli_ui, engine::now_ms, strings};

pub struct StoragePruneRequest {
    pub caches: bool,
    pub all_projects: bool,
    pub dry_run: bool,
}

pub async fn run_storage_status(
    cwd: &Path,
    home: &Path,
    all_projects: bool,
) -> Result<String, String> {
    let workspace_root = if all_projects {
        None
    } else {
        Some(resolve_workspace_root(cwd).map_err(|error| error.to_string())?)
    };
    let status = storage_status(home, workspace_root.as_deref()).await;
    let styled = cli_ui::colors_enabled(std::io::stdout().is_terminal());
    let mut lines = Vec::new();
    lines.push(cli_ui::format_heading(
        t!(
            strings::STORAGE_STATUS_HEADER,
            total = cli_ui::format_bytes(status.total_bytes)
        )
        .as_ref(),
        styled,
    ));
    lines.push(
        t!(
            strings::STORAGE_STATUS_DIRS,
            data_dir = status.data_dir.display().to_string(),
            cache_dir = status.cache_dir.display().to_string()
        )
        .to_string(),
    );
    lines.push(
        t!(
            strings::STORAGE_STATUS_CACHES,
            sandbox = cli_ui::format_bytes(status.caches.sandbox_bytes),
            mcp_catalog = cli_ui::format_bytes(status.caches.mcp_catalog_bytes),
            staging = cli_ui::format_bytes(status.caches.staging_bytes),
            exports = cli_ui::format_bytes(status.caches.exports_bytes)
        )
        .to_string(),
    );
    if status.projects.is_empty() {
        lines.push(t!(strings::STORAGE_STATUS_NO_PROJECTS).to_string());
    } else {
        for project in &status.projects {
            let last_gc = project.last_gc_ms.map_or_else(
                || t!(strings::STORAGE_STATUS_NEVER).to_string(),
                |ms| ms.to_string(),
            );
            lines.push(
                t!(
                    strings::STORAGE_STATUS_PROJECT,
                    key = project.workspace_key.as_str(),
                    total = cli_ui::format_bytes(project.total_bytes),
                    sessions = project.sessions.to_string(),
                    children = project.child_sessions.to_string(),
                    session_db = cli_ui::format_bytes(project.session_db_bytes),
                    spools = cli_ui::format_bytes(project.spool_bytes),
                    logs = cli_ui::format_bytes(project.debug_log_bytes),
                    runs = project.deep_research_runs.to_string(),
                    research = cli_ui::format_bytes(project.deep_research_bytes),
                    last_gc = last_gc
                )
                .to_string(),
            );
        }
    }
    Ok(lines.join("\n"))
}

pub async fn run_storage_prune(
    cwd: &Path,
    home: &Path,
    request: StoragePruneRequest,
) -> Result<String, String> {
    let workspace_root = if request.all_projects {
        None
    } else {
        Some(resolve_workspace_root(cwd).map_err(|error| error.to_string())?)
    };
    let policy = load_storage_policy(home, workspace_root.as_deref()).await;
    let report = prune_storage(
        home,
        workspace_root.as_deref(),
        &PruneOptions {
            policy,
            prune_caches: request.caches,
            all_projects: request.all_projects,
            dry_run: request.dry_run,
            now: now_ms(),
        },
    )
    .await;
    let key = if report.dry_run {
        strings::STORAGE_PRUNE_DRY_RUN
    } else {
        strings::STORAGE_PRUNE_DONE
    };
    Ok(t!(
        key,
        projects = report.projects_scanned.to_string(),
        sessions = report.sessions_removed.to_string(),
        children = report.child_sessions_removed.to_string(),
        spools = report.spool_files_removed.to_string(),
        runs = report.deep_research_runs_removed.to_string(),
        staging = cli_ui::format_bytes(report.staging_bytes_removed),
        caches = cli_ui::format_bytes(report.cache_bytes_removed),
        reclaimed = cli_ui::format_bytes(report.bytes_reclaimed)
    )
    .to_string())
}

async fn load_storage_policy(home: &Path, workspace_root: Option<&Path>) -> StoragePolicy {
    let roots = user_state_roots(home);
    let has_user_db = roots.global_config_db().is_file();
    let has_project_db =
        workspace_root.is_some_and(|root| roots.project(root).config_database().is_file());
    if !has_user_db && !has_project_db {
        return StoragePolicy::default();
    }
    let Some(root) = workspace_root else {
        return StoragePolicy::default();
    };
    let project = bootstrap::open_project_database(root);
    let user = bootstrap::open_user_database(home);
    match bootstrap::open_configuration_writer(project, user, Vec::new()).await {
        Ok(writer) => resolve_storage_policy(writer.configuration()),
        Err(_) => StoragePolicy::default(),
    }
}
