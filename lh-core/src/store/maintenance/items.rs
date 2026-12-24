use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

use crate::{
    project_state::UserStateRoots,
    store::{
        SQLITE_INCREMENTAL_VACUUM_PAGES, checkpoint_wal_truncate, connect_existing_raw,
        incremental_vacuum,
    },
};

use super::inspect::{db_modified_ms, db_sidecar_paths, directory_usage, is_db_locked};

pub(super) struct ItemEntry {
    pub(super) id: String,
    pub(super) db_path: PathBuf,
    pub(super) item_dir: PathBuf,
    pub(super) modified_ms: i64,
    pub(super) total_bytes: u64,
    pub(super) locked: bool,
}

pub(super) async fn expand_children(
    mut queue: VecDeque<String>,
    sessions: &[ItemEntry],
    session_by_id: &HashMap<String, usize>,
    pruned_sessions: &mut HashSet<String>,
    dry_run: bool,
) -> HashSet<String> {
    let mut cascaded = HashSet::new();
    if dry_run {
        return cascaded;
    }
    while let Some(parent_id) = queue.pop_front() {
        let Some(parent) = session_by_id
            .get(&parent_id)
            .and_then(|&idx| sessions.get(idx))
        else {
            continue;
        };
        let parent_path = &parent.db_path;
        for child_id in read_child_ids(parent_path).await {
            let Some(child) = session_by_id
                .get(&child_id)
                .and_then(|&idx| sessions.get(idx))
            else {
                continue;
            };
            if child.locked {
                continue;
            }
            if pruned_sessions.insert(child_id.clone()) {
                cascaded.insert(child_id.clone());
                queue.push_back(child_id);
            }
        }
    }
    cascaded
}

pub(super) async fn refresh_session_timestamps(sessions: &mut [ItemEntry]) {
    for item in sessions.iter_mut() {
        if item.locked {
            continue;
        }
        if let Some(updated_at_ms) = read_session_updated_at_ms(&item.db_path).await {
            item.modified_ms = updated_at_ms;
        }
    }
}

async fn read_session_updated_at_ms(session_db_path: &Path) -> Option<i64> {
    let mut db = connect_existing_raw(session_db_path).await?;
    let rows = toasty::sql::query("SELECT updated_at_ms FROM session_metadata LIMIT 1")
        .exec(&mut db)
        .await
        .ok()?;
    rows.iter()
        .filter_map(|row| row.as_record())
        .filter_map(|record| record.fields.first())
        .find_map(|value| match value {
            toasty::stmt::Value::I64(ms) => Some(*ms),
            _ => None,
        })
}

async fn read_child_ids(parent_db_path: &Path) -> Vec<String> {
    let Some(mut db) = connect_existing_raw(parent_db_path).await else {
        return Vec::new();
    };
    let Ok(rows) = toasty::sql::query("SELECT child_id FROM child_run")
        .exec(&mut db)
        .await
    else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| row.as_record())
        .filter_map(|record| record.fields.first())
        .filter_map(|value| match value {
            toasty::stmt::Value::String(id) => Some(id.clone()),
            _ => None,
        })
        .collect()
}

pub(super) fn collect_items(dir: &Path, check_lock: bool) -> Vec<ItemEntry> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("db") || !path.is_file() {
            continue;
        }
        let Some(id) = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map(ToOwned::to_owned)
        else {
            continue;
        };
        let item_dir = dir.join(&id);
        let mut total_bytes = directory_usage(&item_dir).bytes;
        for sidecar in db_sidecar_paths(&path) {
            if let Ok(meta) = fs::symlink_metadata(&sidecar)
                && meta.is_file()
            {
                total_bytes = total_bytes.saturating_add(meta.len());
            }
        }
        let locked = check_lock && is_db_locked(&path);
        items.push(ItemEntry {
            id,
            modified_ms: db_modified_ms(&path),
            db_path: path,
            item_dir,
            total_bytes,
            locked,
        });
    }
    items
}

pub(super) fn remove_item(item: &ItemEntry) -> u64 {
    let mut reclaimed = 0u64;
    if item.item_dir.is_dir() {
        let bytes = directory_usage(&item.item_dir).bytes;
        if fs::remove_dir_all(&item.item_dir).is_ok() {
            reclaimed = reclaimed.saturating_add(bytes);
        }
    }
    for sidecar in db_sidecar_paths(&item.db_path) {
        if let Ok(meta) = fs::symlink_metadata(&sidecar)
            && meta.is_file()
            && fs::remove_file(&sidecar).is_ok()
        {
            reclaimed = reclaimed.saturating_add(meta.len());
        }
    }
    reclaimed
}

pub(super) fn collect_project_dirs(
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

pub(super) fn clear_directory_contents(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut freed = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        let bytes = directory_usage(&path).bytes;
        let removed = if path.is_dir() {
            fs::remove_dir_all(&path).is_ok()
        } else {
            fs::remove_file(&path).is_ok()
        };
        if removed {
            freed = freed.saturating_add(bytes);
        }
    }
    freed
}

pub(super) async fn compact_database(path: &Path) {
    let Some(mut db) = connect_existing_raw(path).await else {
        return;
    };
    incremental_vacuum(&mut db, SQLITE_INCREMENTAL_VACUUM_PAGES).await;
    checkpoint_wal_truncate(&mut db).await;
}
