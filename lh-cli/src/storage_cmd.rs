use std::{io::IsTerminal, path::Path};

use lh_core::{
    api::{
        project_state::resolve_workspace_root,
        storage::{
            ProjectLimits, ProjectStorageStatus, PruneOptions, PruneReport, ResearchDirectoryUsage,
            StoragePolicy, StoredProject, StoredResearchRun, prune_storage,
            read_only_research_directories, resolve_storage_policy, storage_status,
            stored_projects, stored_research_runs,
        },
    },
    bootstrap,
};
use rust_i18n::t;

use crate::{
    cli_ui, engine::now_ms, sessions::relative_age, startup::frontend_config_keys, strings,
    ui::on_one_line,
};

pub struct StoragePruneRequest {
    pub caches: bool,
    pub deep_research: bool,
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
    let read_only = read_only_research_directories(home, workspace_root.as_deref());
    let styled = cli_ui::colors_enabled(std::io::stdout().is_terminal());
    let caches = amounts([
        (strings::STORAGE_SANDBOX, status.caches.sandbox_bytes),
        (
            strings::STORAGE_MCP_CATALOG,
            status.caches.mcp_catalog_bytes,
        ),
        (strings::STORAGE_STAGING, status.caches.staging_bytes),
        (strings::STORAGE_EXPORTS, status.caches.exports_bytes),
        (strings::STORAGE_LOG_DATABASE, status.log_database_bytes),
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
    let read_only_lines: Vec<String> = read_only
        .iter()
        .map(|usage| format!("  {}", deep_research_line(usage)))
        .collect();
    let read_only_heading = (!read_only_lines.is_empty()).then(|| {
        [
            String::new(),
            heading(&t!(strings::STORAGE_STATUS_READ_ONLY)),
        ]
    });
    let has_removable_research = status
        .projects
        .iter()
        .any(|project| project.deep_research.runs > 0);
    Ok(user_lines
        .into_iter()
        .chain((!caches.is_empty()).then(|| format!("  {caches}")))
        .chain(project_lines)
        .chain(read_only_heading.into_iter().flatten())
        .chain(read_only_lines)
        .chain(deep_research_commands(
            has_removable_research,
            !read_only.is_empty(),
            all_projects,
        ))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn deep_research_commands(
    has_removable: bool,
    has_read_only: bool,
    all_projects: bool,
) -> impl Iterator<Item = String> {
    let (scope, read_text) = if all_projects {
        (
            " --all-projects",
            strings::STORAGE_STATUS_READ_REPORTS_OF_PROJECT,
        )
    } else {
        ("", strings::STORAGE_STATUS_READ_REPORTS)
    };
    let read = (has_removable || has_read_only).then(|| format!("\n{}", t!(read_text)));
    let remove = has_removable
        .then(|| t!(strings::STORAGE_STATUS_REMOVE_DEEP_RESEARCH, scope = scope).to_string());
    read.into_iter().chain(remove)
}

fn deep_research_line(usage: &ResearchDirectoryUsage) -> String {
    t!(
        strings::STORAGE_STATUS_DEEP_RESEARCH,
        runs = usage.runs,
        size = cli_ui::format_bytes(usage.bytes),
        path = usage.path.display().to_string()
    )
    .to_string()
}

fn project_details(project: &ProjectStorageStatus) -> impl Iterator<Item = String> {
    let counts = counted([
        (strings::STORAGE_SESSIONS, project.sessions),
        (strings::STORAGE_SUBAGENT_SESSIONS, project.child_sessions),
    ]);
    let sizes = amounts([
        (strings::STORAGE_DATABASES, project.session_db_bytes),
        (strings::STORAGE_COMMAND_OUTPUT, project.spool_bytes),
    ]);
    let last_cleanup = project.last_gc_ms.map(|cleaned_at_ms| {
        t!(
            strings::STORAGE_LAST_CLEANUP,
            age = relative_age(cleaned_at_ms)
        )
        .to_string()
    });
    let deep_research =
        (project.deep_research.runs > 0).then(|| deep_research_line(&project.deep_research));
    [counts, sizes]
        .into_iter()
        .filter(|line| !line.is_empty())
        .chain(deep_research)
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
            prune_deep_research: request.deep_research,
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
    let deep_research_kept_line = (report.deep_research_runs_kept > 0).then(|| {
        t!(
            strings::STORAGE_PRUNE_DEEP_RESEARCH_KEPT,
            runs = report.deep_research_runs_kept
        )
        .to_string()
    });
    let read_only = if request.deep_research {
        read_only_research_directories(home, workspace_root.as_deref())
    } else {
        Vec::new()
    };
    let read_only_lines = read_only.iter().map(|usage| {
        t!(
            strings::STORAGE_PRUNE_DEEP_RESEARCH_READ_ONLY,
            runs = usage.runs,
            path = usage.path.display().to_string()
        )
        .to_string()
    });
    Ok(std::iter::once(prune_summary(&report))
        .chain(kept_line)
        .chain(deep_research_kept_line)
        .chain(read_only_lines)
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
                strings::STORAGE_DEEP_RESEARCH_RUNS,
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

pub async fn run_storage_reports(
    cwd: &Path,
    home: &Path,
    run_id: Option<&str>,
) -> Result<String, String> {
    let workspace_root = resolve_workspace_root(cwd).map_err(|error| error.to_string())?;
    let stored = stored_research_runs(home, &workspace_root)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(run_id) = run_id {
        let unreadable = stored
            .unreadable_databases
            .iter()
            .find(|database| database.file_stem().is_some_and(|name| name == run_id));
        let run = stored
            .newest_first
            .iter()
            .find(|run| run.run_id == run_id)
            .ok_or_else(|| match unreadable {
                Some(database) => unreadable_line(database),
                None => t!(strings::STORAGE_REPORTS_RUN_NOT_FOUND, run_id = run_id).to_string(),
            })?;
        return run
            .report_markdown
            .as_deref()
            .map(without_control_characters)
            .ok_or_else(|| {
                t!(strings::STORAGE_REPORTS_RUN_WITHOUT_REPORT, run_id = run_id).to_string()
            });
    }
    let lines: Vec<String> = stored
        .newest_first
        .iter()
        .map(report_row)
        .chain(
            stored
                .unreadable_databases
                .iter()
                .map(|database| unreadable_line(database)),
        )
        .collect();
    Ok(if lines.is_empty() {
        t!(strings::STORAGE_REPORTS_NONE).to_string()
    } else {
        without_control_characters(&lines.join("\n"))
    })
}

fn unreadable_line(database: &Path) -> String {
    t!(
        strings::STORAGE_REPORTS_UNREADABLE,
        path = database.display().to_string()
    )
    .to_string()
}

fn without_control_characters(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
        .collect()
}

fn report_row(run: &StoredResearchRun) -> String {
    let row = format!(
        "{}  {:<8}  {}",
        run.run_id,
        relative_age(run.updated_at_ms),
        on_one_line(&run.question)
    );
    match run.report_markdown {
        Some(_) => row,
        None => t!(strings::STORAGE_REPORTS_ROW_WITHOUT_REPORT, row = row).to_string(),
    }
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
            Err(reason) => skipped.push(SkippedProject {
                workspace_key: project.workspace_key,
                reason,
            }),
        }
    }
    (readable, skipped)
}

async fn read_storage_policy(
    home: &Path,
    project: &StoredProject,
) -> Result<StoragePolicy, String> {
    let writer = bootstrap::open_configuration_writer(
        bootstrap::open_stored_project_database(project),
        bootstrap::open_user_database(home),
        frontend_config_keys(),
    )
    .await
    .map_err(|error| error.to_string())?;
    resolve_storage_policy(writer.configuration()).map_err(|setting| setting.to_string())
}
