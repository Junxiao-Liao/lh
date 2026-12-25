use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use super::{
    inspect::{
        db_modified_ms, db_sidecar_paths, directory_usage, is_db_locked, path_modified_time,
    },
    session_record::{SessionRecord, read_session_record},
};

#[derive(Clone, Debug)]
pub(super) struct StoredItem {
    pub(super) id: String,
    pub(super) db_path: PathBuf,
    pub(super) item_dir: PathBuf,
    pub(super) last_used_ms: i64,
    pub(super) total_bytes: u64,
    pub(super) in_use: bool,
}

#[derive(Clone, Debug)]
pub(super) struct SpoolFile {
    pub(super) path: PathBuf,
    pub(super) bytes: u64,
    pub(super) modified: SystemTime,
}

#[derive(Clone, Debug)]
pub(super) struct StoredSession {
    pub(super) item: StoredItem,
    pub(super) parent_id: Option<String>,
    pub(super) spools: Vec<SpoolFile>,
}

#[derive(Debug)]
pub(super) struct ProjectInventory {
    pub(super) sessions: Vec<StoredSession>,
    pub(super) runs: Vec<StoredItem>,
    pub(super) total_bytes: u64,
}

pub(super) async fn take_inventory(project_dir: &Path) -> ProjectInventory {
    ProjectInventory {
        sessions: collect_sessions(&project_dir.join("sessions")).await,
        runs: database_files(&project_dir.join("deep_research"))
            .into_iter()
            .map(|(id, db_path)| {
                let last_used_ms = db_modified_ms(&db_path);
                stored_item(id, db_path, last_used_ms, false)
            })
            .collect(),
        total_bytes: directory_usage(project_dir).bytes,
    }
}

async fn collect_sessions(sessions_dir: &Path) -> Vec<StoredSession> {
    let mut read = Vec::new();
    for (id, db_path) in database_files(sessions_dir) {
        let in_use = is_db_locked(&db_path);
        let modified_ms = db_modified_ms(&db_path);
        let record = if in_use {
            SessionRecord::default()
        } else {
            read_session_record(&db_path).await
        };
        let last_used_ms = record.last_used_ms.unwrap_or(modified_ms);
        read.push((stored_item(id, db_path, last_used_ms, in_use), record));
    }
    let parents = recorded_parents(read.iter().map(|(item, record)| (item.id.as_str(), record)));
    read.into_iter()
        .map(|(item, _)| StoredSession {
            parent_id: parents.get(&item.id).cloned(),
            spools: spool_files(&item.item_dir),
            item,
        })
        .collect()
}

pub(super) fn recorded_parents<'a>(
    records: impl Iterator<Item = (&'a str, &'a SessionRecord)> + Clone,
) -> HashMap<String, String> {
    let listed_by_parent = records.clone().flat_map(|(parent_id, record)| {
        record
            .child_ids
            .iter()
            .map(move |child_id| (child_id.clone(), parent_id.to_owned()))
    });
    let named_by_child = records.filter_map(|(child_id, record)| {
        record
            .parent_id
            .as_ref()
            .map(|parent_id| (child_id.to_owned(), parent_id.clone()))
    });
    listed_by_parent
        .chain(named_by_child)
        .filter(|(child_id, parent_id)| child_id != parent_id)
        .collect()
}

pub(super) fn database_files(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("db"))
        .filter(|path| path.is_file())
        .filter_map(|path| {
            let id = path.file_stem()?.to_str()?.to_owned();
            Some((id, path))
        })
        .collect()
}

fn stored_item(id: String, db_path: PathBuf, last_used_ms: i64, in_use: bool) -> StoredItem {
    let item_dir = db_path.with_file_name(&id);
    StoredItem {
        total_bytes: item_bytes(&db_path, &item_dir),
        id,
        db_path,
        item_dir,
        last_used_ms,
        in_use,
    }
}

fn item_bytes(db_path: &Path, item_dir: &Path) -> u64 {
    db_sidecar_paths(db_path)
        .iter()
        .filter_map(|path| fs::symlink_metadata(path).ok())
        .filter(fs::Metadata::is_file)
        .map(|metadata| metadata.len())
        .fold(directory_usage(item_dir).bytes, u64::saturating_add)
}

fn spool_files(item_dir: &Path) -> Vec<SpoolFile> {
    let Ok(entries) = fs::read_dir(item_dir.join("output")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter_map(|path| {
            let metadata = fs::symlink_metadata(&path).ok()?;
            metadata.is_file().then(|| SpoolFile {
                bytes: metadata.len(),
                modified: path_modified_time(&path),
                path,
            })
        })
        .collect()
}
