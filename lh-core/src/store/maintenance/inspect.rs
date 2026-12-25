use std::{
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use fs4::fs_std::FileExt;

use crate::project_state::{read_last_gc_ms_at, user_state_roots};

use super::{
    items::{database_files, recorded_parents},
    session_record::read_session_record,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct AreaUsage {
    pub files: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectStorageStatus {
    pub workspace_key: String,
    pub root: PathBuf,
    pub total_bytes: u64,
    pub sessions: usize,
    pub child_sessions: usize,
    pub session_db_bytes: u64,
    pub spool_bytes: u64,
    pub debug_log_bytes: u64,
    pub deep_research_runs: usize,
    pub deep_research_bytes: u64,
    pub last_gc_ms: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheStorageStatus {
    pub sandbox_bytes: u64,
    pub mcp_catalog_bytes: u64,
    pub staging_bytes: u64,
    pub exports_bytes: u64,
}

impl CacheStorageStatus {
    pub fn total_bytes(&self) -> u64 {
        self.sandbox_bytes
            .saturating_add(self.mcp_catalog_bytes)
            .saturating_add(self.staging_bytes)
            .saturating_add(self.exports_bytes)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageStatus {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub projects: Vec<ProjectStorageStatus>,
    pub caches: CacheStorageStatus,
    pub total_bytes: u64,
}

pub async fn storage_status(home: &Path, workspace_root: Option<&Path>) -> StorageStatus {
    let roots = user_state_roots(home);
    let mut projects = Vec::new();
    match workspace_root {
        Some(workspace) => {
            let project = roots.project(workspace);
            if project.root().is_dir() {
                projects.push(
                    inspect_project_dir(
                        project.workspace_key().to_owned(),
                        project.root().to_path_buf(),
                    )
                    .await,
                );
            }
        }
        None => {
            if let Ok(entries) = fs::read_dir(roots.projects_dir()) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.is_dir() {
                        continue;
                    }
                    let key = entry.file_name().to_string_lossy().into_owned();
                    projects.push(inspect_project_dir(key, path).await);
                }
            }
            projects.sort_by_key(|item| std::cmp::Reverse(item.total_bytes));
        }
    }
    let caches = CacheStorageStatus {
        sandbox_bytes: directory_usage(&roots.sandbox_cache_dir()).bytes,
        mcp_catalog_bytes: directory_usage(&roots.mcp_catalog_cache_dir()).bytes,
        staging_bytes: directory_usage(&roots.staging_dir()).bytes,
        exports_bytes: directory_usage(&roots.exports_dir()).bytes,
    };
    let project_total: u64 = projects
        .iter()
        .fold(0u64, |acc, item| acc.saturating_add(item.total_bytes));
    let total_bytes = project_total.saturating_add(caches.total_bytes());
    StorageStatus {
        data_dir: roots.data_dir().to_path_buf(),
        cache_dir: roots.cache_dir().to_path_buf(),
        projects,
        caches,
        total_bytes,
    }
}

async fn inspect_project_dir(workspace_key: String, root: PathBuf) -> ProjectStorageStatus {
    let sessions_dir = root.join("sessions");
    let session_counts = count_sessions(&sessions_dir).await;
    let mut session_db_bytes = 0u64;
    let mut spool_bytes = 0u64;
    let mut debug_log_bytes = 0u64;
    if let Ok(entries) = fs::read_dir(&sessions_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_file() {
                session_db_bytes = session_db_bytes.saturating_add(meta.len());
            } else if meta.is_dir() {
                let (spool, debug) = session_subdir_bytes(&path);
                spool_bytes = spool_bytes.saturating_add(spool);
                debug_log_bytes = debug_log_bytes.saturating_add(debug);
            }
        }
    }
    let research_dir = root.join("deep_research");
    let mut deep_research_runs = 0usize;
    let mut deep_research_bytes = 0u64;
    if let Ok(entries) = fs::read_dir(&research_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_file() {
                deep_research_bytes = deep_research_bytes.saturating_add(meta.len());
                if path.extension().and_then(|ext| ext.to_str()) == Some("db") {
                    deep_research_runs += 1;
                }
            } else if meta.is_dir() {
                deep_research_bytes =
                    deep_research_bytes.saturating_add(directory_usage(&path).bytes);
            }
        }
    }
    let total_bytes = directory_usage(&root).bytes;
    let last_gc_ms = read_last_gc_ms_at(&root);
    ProjectStorageStatus {
        workspace_key,
        root,
        total_bytes,
        sessions: session_counts.conversations,
        child_sessions: session_counts.children,
        session_db_bytes,
        spool_bytes,
        debug_log_bytes,
        deep_research_runs,
        deep_research_bytes,
        last_gc_ms,
    }
}

struct SessionCounts {
    conversations: usize,
    children: usize,
}

async fn count_sessions(sessions_dir: &Path) -> SessionCounts {
    let mut records = Vec::new();
    for (id, db_path) in database_files(sessions_dir) {
        records.push((id, read_session_record(&db_path).await));
    }
    let parents = recorded_parents(records.iter().map(|(id, record)| (id.as_str(), record)));
    let children = records
        .iter()
        .filter(|(id, _)| parents.contains_key(id))
        .count();
    SessionCounts {
        conversations: records.len().saturating_sub(children),
        children,
    }
}

fn session_subdir_bytes(session_dir: &Path) -> (u64, u64) {
    let mut spool = 0u64;
    let mut debug = 0u64;
    let Ok(entries) = fs::read_dir(session_dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_file() {
            let name = entry.file_name();
            let is_debug = name
                .to_str()
                .is_some_and(|text| text.starts_with("debug") && text.ends_with(".jsonl"));
            if is_debug {
                debug = debug.saturating_add(meta.len());
            } else {
                spool = spool.saturating_add(meta.len());
            }
        } else if meta.is_dir() {
            spool = spool.saturating_add(directory_usage(&path).bytes);
        }
    }
    (spool, debug)
}

pub(super) fn directory_usage(path: &Path) -> AreaUsage {
    let mut usage = AreaUsage::default();
    accumulate_usage(path, &mut usage);
    usage
}

fn accumulate_usage(path: &Path, usage: &mut AreaUsage) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    if meta.is_file() {
        usage.files = usage.files.saturating_add(1);
        usage.bytes = usage.bytes.saturating_add(meta.len());
        return;
    }
    if !meta.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        accumulate_usage(&entry.path(), usage);
    }
}

pub(super) fn db_sidecar_paths(db_path: &Path) -> [PathBuf; 6] {
    let append = |suffix: &str| {
        let mut name = db_path.as_os_str().to_os_string();
        name.push(suffix);
        PathBuf::from(name)
    };
    [
        db_path.to_path_buf(),
        append("-wal"),
        append("-shm"),
        append(".lock"),
        append(".init.lock"),
        append(".access.lock"),
    ]
}

pub(super) fn is_db_locked(db_path: &Path) -> bool {
    for suffix in [".lock", ".access.lock"] {
        let mut name = db_path.as_os_str().to_os_string();
        name.push(suffix);
        let lock_path = PathBuf::from(name);
        if !lock_path.is_file() {
            continue;
        }
        let Ok(file) = OpenOptions::new().read(true).write(true).open(&lock_path) else {
            return true;
        };
        match file.try_lock_exclusive() {
            Ok(true) => {
                let _ = file.unlock();
            }
            Ok(false) => return true,
            Err(_) => return true,
        }
    }
    false
}

pub(super) fn db_modified_ms(db_path: &Path) -> i64 {
    let mut wal_name = db_path.as_os_str().to_os_string();
    wal_name.push("-wal");
    let wal_path = PathBuf::from(wal_name);
    let main_ms = path_modified_ms(db_path);
    let wal_ms = path_modified_ms(&wal_path);
    main_ms.max(wal_ms)
}

pub(super) fn path_modified_ms(path: &Path) -> i64 {
    fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_millis() as i64)
}

pub(super) fn path_modified_time(path: &Path) -> SystemTime {
    fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .unwrap_or(UNIX_EPOCH)
}
