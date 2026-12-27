use std::{
    cmp::Reverse,
    io,
    path::{Path, PathBuf},
};

use rusqlite::Connection;

use crate::{
    project_state::{
        StagingDirectory, copy_database, legacy_deep_research_directories, read_workspace_root_at,
        user_state_roots,
    },
    store::with_existing_database,
};

use super::{
    inspect::{database_modified_ms, directory_usage, is_db_locked},
    items::{database_files, stored_item},
    prune_report::PruneReport,
    removal::remove_unused_item,
    stored_project::stored_projects,
};

const RUN_TABLES: [&str; 2] = ["deep_research_run", "research_run"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredResearchRun {
    pub run_id: String,
    pub question: String,
    pub updated_at_ms: i64,
    pub report_markdown: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoredResearchRuns {
    pub newest_first: Vec<StoredResearchRun>,
    pub unreadable_databases: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResearchDirectoryUsage {
    pub path: PathBuf,
    pub runs: usize,
    pub bytes: u64,
}

pub(super) fn research_directory(project_dir: &Path) -> PathBuf {
    project_dir.join("deep_research")
}

pub(super) fn research_directory_usage(path: PathBuf) -> ResearchDirectoryUsage {
    ResearchDirectoryUsage {
        runs: database_files(&path).len(),
        bytes: directory_usage(&path).bytes,
        path,
    }
}

pub fn read_only_research_directories(
    home: &Path,
    workspace_root: Option<&Path>,
) -> Vec<ResearchDirectoryUsage> {
    let workspaces = match workspace_root {
        Some(workspace) => vec![workspace.to_path_buf()],
        None => stored_projects(home, None)
            .iter()
            .filter_map(|project| read_workspace_root_at(&project.directory))
            .collect(),
    };
    workspaces
        .iter()
        .flat_map(|workspace| legacy_deep_research_directories(workspace))
        .map(research_directory_usage)
        .filter(|usage| usage.runs > 0)
        .collect()
}

pub(super) fn prune_research_runs(project_dir: &Path, dry_run: bool) -> PruneReport {
    database_files(&research_directory(project_dir))
        .into_iter()
        .map(|(id, db_path)| {
            let last_used_ms = database_modified_ms(&db_path);
            let in_use = is_db_locked(&db_path);
            let run = stored_item(id, db_path, last_used_ms, in_use);
            let freed = if dry_run {
                (!run.in_use).then_some(run.total_bytes)
            } else {
                remove_unused_item(&run)
            };
            freed.map_or_else(
                PruneReport::for_kept_research_run,
                PruneReport::for_research_run,
            )
        })
        .fold(PruneReport::default(), PruneReport::merged)
}

pub async fn stored_research_runs(
    home: &Path,
    workspace_root: &Path,
) -> io::Result<StoredResearchRuns> {
    let roots = user_state_roots(home);
    let databases: Vec<PathBuf> =
        std::iter::once(roots.project(workspace_root).deep_research_directory())
            .chain(legacy_deep_research_directories(workspace_root))
            .flat_map(|directory| database_files(&directory))
            .map(|(_, database)| database)
            .collect();
    let mut runs = StoredResearchRuns::default();
    if databases.is_empty() {
        return Ok(runs);
    }
    let copies = StagingDirectory::create(&roots.staging_dir())?;
    for (position, database) in databases.into_iter().enumerate() {
        let copy = copies.path().join(format!("{position}.db"));
        let run = match copy_database(&database, &copy) {
            Ok(()) => read_run(&copy).await,
            Err(_) => None,
        };
        match run {
            Some(run) => runs.newest_first.push(run),
            None => runs.unreadable_databases.push(database),
        }
    }
    runs.newest_first
        .sort_by_key(|run| Reverse(run.updated_at_ms));
    Ok(runs)
}

async fn read_run(copy: &Path) -> Option<StoredResearchRun> {
    with_existing_database(copy, |database| {
        Ok(RUN_TABLES
            .iter()
            .find_map(|table| run_in_table(database, table).ok()))
    })
    .await
    .flatten()
}

fn run_in_table(database: &Connection, table: &str) -> rusqlite::Result<StoredResearchRun> {
    let query = format!("SELECT run_id, question, updated_at_ms, report_markdown FROM {table}");
    database.query_row(&query, (), |row| {
        Ok(StoredResearchRun {
            run_id: row.get(0)?,
            question: row.get(1)?,
            updated_at_ms: row.get(2)?,
            report_markdown: row
                .get::<_, Option<String>>(3)?
                .filter(|markdown| !markdown.trim().is_empty()),
        })
    })
}
