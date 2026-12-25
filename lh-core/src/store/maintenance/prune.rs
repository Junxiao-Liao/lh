use std::{fs, path::Path};

use crate::{
    project_state::{
        UserStateRoots, read_last_gc_ms_at, record_last_gc_ms_at, stale_staging_bytes,
        sweep_stale_staging, user_state_roots,
    },
    store::{LockFile, TimestampMs},
};

use super::{
    inspect::directory_usage,
    items::take_inventory,
    keys::{ACTIVE_SANDBOXES_DIRECTORY, GC_INTERVAL_MS, StoragePolicy},
    prune_report::PruneReport,
    removal::{carry_out, clear_directory_contents, compact_database},
    removal_plan::plan_removal,
    research_runs::prune_research_runs,
    stored_project::ProjectLimits,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PruneOptions {
    pub projects: Vec<ProjectLimits>,
    pub prune_caches: bool,
    pub prune_deep_research: bool,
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
    let mut report = prune_project(
        project_dir,
        policy,
        ProjectPruneOptions {
            deep_research: false,
            dry_run: false,
        },
        now,
    )
    .await;
    record_last_gc_ms_at(project_dir, now.0);
    report.staging_bytes_removed = report
        .staging_bytes_removed
        .saturating_add(staging_bytes_removed);
    report.bytes_reclaimed = report.bytes_reclaimed.saturating_add(staging_bytes_removed);
    Some(report)
}

pub async fn prune_storage(home: &Path, options: &PruneOptions) -> PruneReport {
    let roots = user_state_roots(home);
    let staging_dir = roots.staging_dir();
    let staging_bytes = if options.dry_run {
        stale_staging_bytes(&staging_dir)
    } else {
        sweep_stale_staging(&staging_dir)
    };
    let mut total = PruneReport {
        dry_run: options.dry_run,
        staging_bytes_removed: staging_bytes,
        bytes_reclaimed: staging_bytes,
        ..PruneReport::default()
    };

    let project_options = ProjectPruneOptions {
        deep_research: options.prune_deep_research,
        dry_run: options.dry_run,
    };
    for ProjectLimits { project, policy } in &options.projects {
        let project_report =
            prune_project(&project.directory, *policy, project_options, options.now).await;
        if !options.dry_run {
            record_last_gc_ms_at(&project.directory, options.now.0);
        }
        total = total.merged(project_report);
    }

    if !options.dry_run && total.bytes_reclaimed > 0 {
        compact_database(&roots.global_config_db()).await;
        compact_database(&roots.auth_db()).await;
    }

    if options.prune_caches {
        total = total.merged(prune_caches(&roots, options.dry_run));
    }

    total
}

fn prune_caches(roots: &UserStateRoots, dry_run: bool) -> PruneReport {
    let sandbox_cache = roots.sandbox_cache_dir();
    let sandbox_cache_kept = is_sandbox_cache_in_use(&sandbox_cache);
    let unused_sandbox_cache = (!sandbox_cache_kept).then_some(sandbox_cache);
    let freed = unused_sandbox_cache
        .into_iter()
        .chain([roots.mcp_catalog_cache_dir()])
        .map(|directory| {
            if dry_run {
                directory_usage(&directory).bytes
            } else {
                clear_directory_contents(&directory)
            }
        })
        .fold(0, u64::saturating_add);
    PruneReport {
        cache_bytes_removed: freed,
        bytes_reclaimed: freed,
        sandbox_cache_kept,
        ..PruneReport::default()
    }
}

fn is_sandbox_cache_in_use(sandbox_cache: &Path) -> bool {
    fs::read_dir(sandbox_cache.join(ACTIVE_SANDBOXES_DIRECTORY))
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| LockFile::is_held(&entry.path()))
}

#[derive(Clone, Copy)]
struct ProjectPruneOptions {
    deep_research: bool,
    dry_run: bool,
}

async fn prune_project(
    project_dir: &Path,
    policy: StoragePolicy,
    options: ProjectPruneOptions,
    now: TimestampMs,
) -> PruneReport {
    let ProjectPruneOptions {
        deep_research,
        dry_run,
    } = options;
    let report = PruneReport {
        projects_scanned: 1,
        dry_run,
        ..PruneReport::default()
    };
    if !project_dir.is_dir() {
        return report;
    }
    let plan = plan_removal(take_inventory(project_dir).await, policy, now);
    let research = if deep_research {
        prune_research_runs(project_dir, dry_run)
    } else {
        PruneReport::default()
    };
    if dry_run {
        return report.merged(PruneReport::planned(&plan)).merged(research);
    }
    let removed = carry_out(&plan).await.merged(research);
    if removed.removed_items() > 0 {
        compact_database(&project_dir.join("config.db")).await;
    }
    report.merged(removed)
}
