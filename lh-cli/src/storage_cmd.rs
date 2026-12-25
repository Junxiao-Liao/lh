use std::{io::IsTerminal, path::Path};

use lh_core::{
    api::{
        config::ConfigurationError,
        project_state::resolve_workspace_root,
        storage::{
            ProjectLimits, ProjectStorageStatus, PruneOptions, PruneReport, StoragePolicy,
            StoredProject, prune_storage, resolve_storage_policy, storage_status, stored_projects,
        },
    },
    bootstrap,
};
use rust_i18n::t;

use crate::{
    cli_ui, engine::now_ms, sessions::relative_age, startup::frontend_config_keys, strings,
};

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
    let caches = amounts([
        (strings::STORAGE_SANDBOX, status.caches.sandbox_bytes),
        (
            strings::STORAGE_MCP_CATALOG,
            status.caches.mcp_catalog_bytes,
        ),
        (strings::STORAGE_STAGING, status.caches.staging_bytes),
        (strings::STORAGE_EXPORTS, status.caches.exports_bytes),
    ]);
    let heading = |text: &str| cli_ui::format_heading(text, styled);
    let user_lines = [
        heading(&t!(
            strings::STORAGE_STATUS_TOTAL,
            total = cli_ui::format_bytes(status.total_bytes)
        )),
        t!(
            strings::STORAGE_STATUS_DATA,
            path = status.data_dir.display().to_string()
        )
        .to_string(),
        t!(
            strings::STORAGE_STATUS_CACHE,
            path = status.cache_dir.display().to_string()
        )
        .to_string(),
    ];
    let project_lines = status.projects.iter().flat_map(|project| {
        [
            String::new(),
            heading(&t!(
                strings::STORAGE_STATUS_PROJECT,
                key = project.workspace_key.as_str(),
                total = cli_ui::format_bytes(project.total_bytes)
            )),
        ]
        .into_iter()
        .chain(project_details(project).map(|details| format!("  {details}")))
    });
    Ok(user_lines
        .into_iter()
        .chain((!caches.is_empty()).then(|| format!("  {caches}")))
        .chain(project_lines)
        .collect::<Vec<_>>()
        .join("\n"))
}

fn project_details(project: &ProjectStorageStatus) -> impl Iterator<Item = String> {
    let counts = counted([
        (strings::STORAGE_SESSIONS, project.sessions),
        (strings::STORAGE_SUBAGENT_SESSIONS, project.child_sessions),
        (strings::STORAGE_RESEARCH_RUNS, project.deep_research_runs),
    ]);
    let sizes = amounts([
        (strings::STORAGE_DATABASES, project.session_db_bytes),
        (strings::STORAGE_COMMAND_OUTPUT, project.spool_bytes),
        (strings::STORAGE_DEBUG_LOGS, project.debug_log_bytes),
        (strings::STORAGE_RESEARCH, project.deep_research_bytes),
    ]);
    let last_cleanup = project.last_gc_ms.map(|cleaned_at_ms| {
        t!(
            strings::STORAGE_LAST_CLEANUP,
            age = relative_age(cleaned_at_ms)
        )
        .to_string()
    });
    [counts, sizes]
        .into_iter()
        .filter(|line| !line.is_empty())
        .chain(last_cleanup)
}

fn counted<const N: usize>(parts: [(&str, usize); N]) -> String {
    joined(
        parts
            .into_iter()
            .filter(|(_, count)| *count > 0)
            .map(|(name, count)| (name, count.to_string())),
    )
}

fn amounts<const N: usize>(parts: [(&str, u64); N]) -> String {
    joined(
        parts
            .into_iter()
            .filter(|(_, bytes)| *bytes > 0)
            .map(|(name, bytes)| (name, cli_ui::format_bytes(bytes))),
    )
}

fn joined<'a>(parts: impl Iterator<Item = (&'a str, String)>) -> String {
    parts
        .map(|(name, value)| format!("{} {value}", t!(name)))
        .collect::<Vec<_>>()
        .join(", ")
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
    let removed = [
        counted([
            (strings::STORAGE_SESSIONS, report.sessions_removed),
            (
                strings::STORAGE_SUBAGENT_SESSIONS,
                report.child_sessions_removed,
            ),
            (
                strings::STORAGE_COMMAND_OUTPUT_FILES,
                report.spool_files_removed,
            ),
            (
                strings::STORAGE_RESEARCH_RUNS,
                report.deep_research_runs_removed,
            ),
        ]),
        amounts([
            (strings::STORAGE_STAGING, report.staging_bytes_removed),
            (strings::STORAGE_CACHES, report.cache_bytes_removed),
        ]),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(", ");
    if removed.is_empty() {
        return t!(strings::STORAGE_PRUNE_NOTHING).to_string();
    }
    let key = if report.dry_run {
        strings::STORAGE_PRUNE_DRY_RUN
    } else {
        strings::STORAGE_PRUNE_DONE
    };
    t!(
        key,
        removed = removed,
        freed = cli_ui::format_bytes(report.bytes_reclaimed)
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
