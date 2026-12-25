use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{
    project_state::{
        UserStateRoots, read_last_gc_ms_at, record_last_gc_ms_at, sweep_stale_staging,
        user_state_roots,
    },
    store::TimestampMs,
};

use super::{
    inspect::directory_usage,
    items::take_inventory,
    keys::{GC_INTERVAL_MS, StoragePolicy},
    prune_report::PruneReport,
    removal::{carry_out, clear_directory_contents, compact_database},
    removal_plan::plan_removal,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PruneOptions {
    pub policy: StoragePolicy,
    pub prune_caches: bool,
    pub all_projects: bool,
    pub dry_run: bool,
    pub now: TimestampMs,
}

pub async fn maybe_run_throttled_gc(
    workspace_root: &Path,
    home: &Path,
    policy: StoragePolicy,
    now: TimestampMs,
) -> Option<PruneReport> {
    let roots = user_state_roots(home);
    let staging_bytes_removed = sweep_stale_staging(&roots.staging_dir());
    let project = roots.project(workspace_root);
    let project_dir = project.root();
    if !project_dir.is_dir() {
        return None;
    }
    if let Some(last_gc_ms) = read_last_gc_ms_at(project_dir)
        && now.0.saturating_sub(last_gc_ms) < GC_INTERVAL_MS
    {
        return None;
    }
    let mut report = prune_project(project_dir, policy, false, now).await;
    record_last_gc_ms_at(project_dir, now.0);
    report.staging_bytes_removed = report
        .staging_bytes_removed
        .saturating_add(staging_bytes_removed);
    report.bytes_reclaimed = report.bytes_reclaimed.saturating_add(staging_bytes_removed);
    Some(report)
}

pub async fn prune_storage(
    home: &Path,
    workspace_root: Option<&Path>,
    options: &PruneOptions,
) -> PruneReport {
    let roots = user_state_roots(home);
    let mut total = PruneReport {
        dry_run: options.dry_run,
        ..PruneReport::default()
    };
    if options.dry_run {
        if options.prune_caches {
            let staging = directory_usage(&roots.staging_dir()).bytes;
            total.staging_bytes_removed = staging;
            total.bytes_reclaimed = total.bytes_reclaimed.saturating_add(staging);
        }
    } else {
        let staging = sweep_stale_staging(&roots.staging_dir());
        total.staging_bytes_removed = staging;
        total.bytes_reclaimed = total.bytes_reclaimed.saturating_add(staging);
    }

    let project_dirs = collect_project_dirs(&roots, workspace_root, options.all_projects);
    for project_dir in project_dirs {
        let project_report =
            prune_project(&project_dir, options.policy, options.dry_run, options.now).await;
        if !options.dry_run {
            record_last_gc_ms_at(&project_dir, options.now.0);
        }
        total = total.merged(project_report);
    }

    if !options.dry_run && total.bytes_reclaimed > 0 {
        compact_database(&roots.global_config_db()).await;
        compact_database(&roots.auth_db()).await;
    }

    if options.prune_caches {
        for cache_dir in [roots.sandbox_cache_dir(), roots.mcp_catalog_cache_dir()] {
            let freed = if options.dry_run {
                directory_usage(&cache_dir).bytes
            } else {
                clear_directory_contents(&cache_dir)
            };
            total.cache_bytes_removed = total.cache_bytes_removed.saturating_add(freed);
            total.bytes_reclaimed = total.bytes_reclaimed.saturating_add(freed);
        }
    }

    total
}

pub async fn prune_project(
    project_dir: &Path,
    policy: StoragePolicy,
    dry_run: bool,
    now: TimestampMs,
) -> PruneReport {
    let report = PruneReport {
        projects_scanned: 1,
        dry_run,
        ..PruneReport::default()
    };
    if !project_dir.is_dir() {
        return report;
    }
    let plan = plan_removal(take_inventory(project_dir).await, policy, now);
    if dry_run {
        return report.merged(PruneReport::planned(&plan));
    }
    let removed = carry_out(&plan).await;
    if removed.removed_items() > 0 {
        compact_database(&project_dir.join("config.db")).await;
    }
    report.merged(removed)
}

fn collect_project_dirs(
    roots: &UserStateRoots,
    workspace_root: Option<&Path>,
    all_projects: bool,
) -> Vec<PathBuf> {
    if !all_projects && let Some(workspace) = workspace_root {
        let dir = roots.project(workspace).root().to_path_buf();
        return if dir.is_dir() { vec![dir] } else { Vec::new() };
    }
    let Ok(entries) = fs::read_dir(roots.projects_dir()) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}
