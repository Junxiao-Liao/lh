use std::{io::IsTerminal, path::Path};

use lh_core::{
    api::{
        config::ConfigurationError,
        project_state::resolve_workspace_root,
        storage::{
            ProjectLimits, PruneOptions, PruneReport, StoragePolicy, StoredProject, prune_storage,
            resolve_storage_policy, storage_status, stored_projects,
        },
    },
    bootstrap,
};
use rust_i18n::t;

use crate::{cli_ui, engine::now_ms, startup::frontend_config_keys, strings};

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
    let status = Box::pin(storage_status(home, workspace_root.as_deref())).await;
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
    let projects = stored_projects(home, workspace_root.as_deref());
    let (readable, skipped) = read_project_limits(home, projects).await;
    if !request.all_projects
        && let Some(unreadable) = skipped.first()
    {
        return Err(t!(
            strings::STORAGE_PRUNE_REFUSED,
            reason = unreadable.reason.as_str()
        )
        .to_string());
    }
    let report = prune_storage(
        home,
        &PruneOptions {
            projects: readable,
            prune_caches: request.caches,
            dry_run: request.dry_run,
            now: now_ms(),
        },
    )
    .await;
    let skipped_lines = skipped.iter().map(|project| {
        t!(
            strings::STORAGE_PRUNE_SKIPPED,
            key = project.workspace_key.as_str(),
            reason = project.reason.as_str()
        )
        .to_string()
    });
    let kept_line = report
        .sandbox_cache_kept
        .then(|| t!(strings::STORAGE_PRUNE_SANDBOX_KEPT).to_string());
    Ok(std::iter::once(prune_summary(&report))
        .chain(kept_line)
        .chain(skipped_lines)
        .collect::<Vec<_>>()
        .join("\n"))
}

fn prune_summary(report: &PruneReport) -> String {
    let key = if report.dry_run {
        strings::STORAGE_PRUNE_DRY_RUN
    } else {
        strings::STORAGE_PRUNE_DONE
    };
    t!(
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
    .to_string()
}

struct SkippedProject {
    workspace_key: String,
    reason: String,
}

async fn read_project_limits(
    home: &Path,
    projects: Vec<StoredProject>,
) -> (Vec<ProjectLimits>, Vec<SkippedProject>) {
    let mut readable = Vec::new();
    let mut skipped = Vec::new();
    for project in projects {
        match read_storage_policy(home, &project).await {
            Ok(policy) => readable.push(ProjectLimits { project, policy }),
            Err(error) => skipped.push(SkippedProject {
                workspace_key: project.workspace_key,
                reason: error.to_string(),
            }),
        }
    }
    (readable, skipped)
}

async fn read_storage_policy(
    home: &Path,
    project: &StoredProject,
) -> Result<StoragePolicy, ConfigurationError> {
    let writer = bootstrap::open_configuration_writer(
        bootstrap::open_stored_project_database(project),
        bootstrap::open_user_database(home),
        frontend_config_keys(),
    )
    .await?;
    Ok(resolve_storage_policy(writer.configuration()))
}
