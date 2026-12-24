use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::{
    project_state::{
        read_last_gc_ms_at, record_last_gc_ms_at, sweep_stale_staging, user_state_roots,
    },
    store::TimestampMs,
};

use super::{
    inspect::{directory_usage, path_modified_time},
    items::{
        ItemEntry, clear_directory_contents, collect_items, collect_project_dirs, compact_database,
        expand_children, refresh_session_timestamps, remove_item,
    },
    keys::{GC_INTERVAL_MS, StoragePolicy},
};

const MS_PER_DAY: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PruneOptions {
    pub policy: StoragePolicy,
    pub prune_caches: bool,
    pub all_projects: bool,
    pub dry_run: bool,
    pub now: TimestampMs,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PruneReport {
    pub projects_scanned: usize,
    pub sessions_removed: usize,
    pub child_sessions_removed: usize,
    pub spool_files_removed: usize,
    pub deep_research_runs_removed: usize,
    pub staging_bytes_removed: u64,
    pub cache_bytes_removed: u64,
    pub bytes_reclaimed: u64,
    pub dry_run: bool,
}

impl PruneReport {
    fn merge(&mut self, other: &PruneReport) {
        self.projects_scanned += other.projects_scanned;
        self.sessions_removed += other.sessions_removed;
        self.child_sessions_removed += other.child_sessions_removed;
        self.spool_files_removed += other.spool_files_removed;
        self.deep_research_runs_removed += other.deep_research_runs_removed;
        self.staging_bytes_removed = self
            .staging_bytes_removed
            .saturating_add(other.staging_bytes_removed);
        self.cache_bytes_removed = self
            .cache_bytes_removed
            .saturating_add(other.cache_bytes_removed);
        self.bytes_reclaimed = self.bytes_reclaimed.saturating_add(other.bytes_reclaimed);
    }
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
    record_last_gc_ms_at(project_dir, now.0);
    let mut report = prune_project(project_dir, policy, false, now).await;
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
        total.merge(&project_report);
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
    let mut report = PruneReport {
        projects_scanned: 1,
        dry_run,
        ..PruneReport::default()
    };
    if !project_dir.is_dir() {
        return report;
    }
    let max_age_ms = i64::from(policy.max_session_age_days).saturating_mul(MS_PER_DAY);
    let mut sessions = collect_items(&project_dir.join("sessions"), true);
    refresh_session_timestamps(&mut sessions).await;
    let mut runs = collect_items(&project_dir.join("deep_research"), false);
    sessions.sort_by_key(|item| std::cmp::Reverse(item.modified_ms));
    runs.sort_by_key(|item| std::cmp::Reverse(item.modified_ms));

    let session_by_id: HashMap<String, usize> = sessions
        .iter()
        .enumerate()
        .map(|(index, item)| (item.id.clone(), index))
        .collect();
    let mut pruned_sessions = prune_expired_sessions(
        SessionExpiryPrune {
            sessions: &sessions,
            session_by_id: &session_by_id,
            max_age_ms,
            max_sessions: policy.max_sessions_per_project as usize,
            dry_run,
            now,
        },
        &mut report,
    )
    .await;

    let mut pruned_runs = prune_expired_runs(
        &runs,
        max_age_ms,
        policy.max_deep_research_runs_per_project as usize,
        dry_run,
        now,
        &mut report,
    );

    let mut current_bytes = directory_usage(project_dir)
        .bytes
        .saturating_sub(if dry_run { report.bytes_reclaimed } else { 0 });
    if current_bytes > policy.max_project_bytes {
        prune_project_spools(
            &sessions,
            &pruned_sessions,
            policy.max_project_bytes,
            &mut current_bytes,
            dry_run,
            &mut report,
        );
    }
    if current_bytes > policy.max_project_bytes {
        prune_over_budget_items(BudgetPruneContext {
            sessions: &sessions,
            session_by_id: &session_by_id,
            runs: &runs,
            pruned_sessions: &mut pruned_sessions,
            pruned_runs: &mut pruned_runs,
            max_project_bytes: policy.max_project_bytes,
            current_bytes: &mut current_bytes,
            dry_run,
            report: &mut report,
        })
        .await;
    }

    if !dry_run
        && (report.sessions_removed > 0
            || report.child_sessions_removed > 0
            || report.deep_research_runs_removed > 0
            || report.spool_files_removed > 0)
    {
        compact_database(&project_dir.join("config.db")).await;
    }
    report
}

struct SessionExpiryPrune<'a> {
    sessions: &'a [ItemEntry],
    session_by_id: &'a HashMap<String, usize>,
    max_age_ms: i64,
    max_sessions: usize,
    dry_run: bool,
    now: TimestampMs,
}

async fn prune_expired_sessions(
    spec: SessionExpiryPrune<'_>,
    report: &mut PruneReport,
) -> HashSet<String> {
    let mut pruned_sessions: HashSet<String> = HashSet::new();
    let mut seeds: VecDeque<String> = VecDeque::new();
    for (index, item) in spec.sessions.iter().enumerate() {
        if item.locked {
            continue;
        }
        let expired = spec.now.0.saturating_sub(item.modified_ms) > spec.max_age_ms;
        let over_count = index >= spec.max_sessions;
        if (expired || over_count) && pruned_sessions.insert(item.id.clone()) {
            seeds.push_back(item.id.clone());
        }
    }
    let child_ids = expand_children(
        seeds,
        spec.sessions,
        spec.session_by_id,
        &mut pruned_sessions,
        spec.dry_run,
    )
    .await;
    for item in spec.sessions {
        if !pruned_sessions.contains(&item.id) {
            continue;
        }
        let bytes = if spec.dry_run {
            item.total_bytes
        } else {
            remove_item(item)
        };
        if child_ids.contains(&item.id) {
            report.child_sessions_removed += 1;
        } else {
            report.sessions_removed += 1;
        }
        report.bytes_reclaimed = report.bytes_reclaimed.saturating_add(bytes);
    }
    pruned_sessions
}

fn prune_expired_runs(
    runs: &[ItemEntry],
    max_age_ms: i64,
    max_runs: usize,
    dry_run: bool,
    now: TimestampMs,
    report: &mut PruneReport,
) -> HashSet<String> {
    let mut pruned_runs: HashSet<String> = HashSet::new();
    for (index, item) in runs.iter().enumerate() {
        if item.locked {
            continue;
        }
        let expired = now.0.saturating_sub(item.modified_ms) > max_age_ms;
        let over_count = index >= max_runs;
        if (expired || over_count) && pruned_runs.insert(item.id.clone()) {
            let bytes = if dry_run {
                item.total_bytes
            } else {
                remove_item(item)
            };
            report.deep_research_runs_removed += 1;
            report.bytes_reclaimed = report.bytes_reclaimed.saturating_add(bytes);
        }
    }
    pruned_runs
}

struct BudgetPruneContext<'a> {
    sessions: &'a [ItemEntry],
    session_by_id: &'a HashMap<String, usize>,
    runs: &'a [ItemEntry],
    pruned_sessions: &'a mut HashSet<String>,
    pruned_runs: &'a mut HashSet<String>,
    max_project_bytes: u64,
    current_bytes: &'a mut u64,
    dry_run: bool,
    report: &'a mut PruneReport,
}

async fn prune_over_budget_items(ctx: BudgetPruneContext<'_>) {
    for item in ctx.runs.iter().rev() {
        if *ctx.current_bytes <= ctx.max_project_bytes {
            return;
        }
        if item.locked || !ctx.pruned_runs.insert(item.id.clone()) {
            continue;
        }
        let bytes = if ctx.dry_run {
            item.total_bytes
        } else {
            remove_item(item)
        };
        *ctx.current_bytes = ctx.current_bytes.saturating_sub(bytes);
        ctx.report.deep_research_runs_removed += 1;
        ctx.report.bytes_reclaimed = ctx.report.bytes_reclaimed.saturating_add(bytes);
    }
    for item in ctx.sessions.iter().rev() {
        if *ctx.current_bytes <= ctx.max_project_bytes {
            return;
        }
        if item.locked || !ctx.pruned_sessions.insert(item.id.clone()) {
            continue;
        }
        let mut seeds = VecDeque::new();
        seeds.push_back(item.id.clone());
        let child_ids = expand_children(
            seeds,
            ctx.sessions,
            ctx.session_by_id,
            ctx.pruned_sessions,
            ctx.dry_run,
        )
        .await;
        let bytes = if ctx.dry_run {
            item.total_bytes
        } else {
            remove_item(item)
        };
        *ctx.current_bytes = ctx.current_bytes.saturating_sub(bytes);
        ctx.report.sessions_removed += 1;
        ctx.report.bytes_reclaimed = ctx.report.bytes_reclaimed.saturating_add(bytes);
        for child_id in child_ids {
            if let Some(child) = ctx
                .session_by_id
                .get(&child_id)
                .and_then(|&idx| ctx.sessions.get(idx))
            {
                let child_bytes = if ctx.dry_run {
                    child.total_bytes
                } else {
                    remove_item(child)
                };
                *ctx.current_bytes = ctx.current_bytes.saturating_sub(child_bytes);
                ctx.report.child_sessions_removed += 1;
                ctx.report.bytes_reclaimed = ctx.report.bytes_reclaimed.saturating_add(child_bytes);
            }
        }
    }
}

fn prune_project_spools(
    sessions: &[ItemEntry],
    pruned_sessions: &HashSet<String>,
    max_project_bytes: u64,
    current_bytes: &mut u64,
    dry_run: bool,
    report: &mut PruneReport,
) {
    let mut spools: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    for item in sessions {
        if item.locked || pruned_sessions.contains(&item.id) {
            continue;
        }
        let output_dir = item.item_dir.join("output");
        let Ok(entries) = fs::read_dir(output_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_file() {
                spools.push((path.clone(), meta.len(), path_modified_time(&path)));
            }
        }
    }
    spools.sort_by_key(|(_, _, modified)| *modified);
    for (path, len, _) in spools {
        if *current_bytes <= max_project_bytes {
            break;
        }
        let removed = if dry_run {
            true
        } else {
            fs::remove_file(&path).is_ok()
        };
        if removed {
            *current_bytes = current_bytes.saturating_sub(len);
            report.spool_files_removed += 1;
            report.bytes_reclaimed = report.bytes_reclaimed.saturating_add(len);
        }
    }
}
