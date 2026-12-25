use std::{fs, path::Path};

use crate::{
    project_state::{database_access_lock, database_use_lock},
    store::{
        LockFile, SQLITE_INCREMENTAL_VACUUM_PAGES, checkpoint_wal_truncate, connect_existing_raw,
        incremental_vacuum,
    },
};

use super::{
    inspect::{db_modified_ms, db_sidecar_paths, directory_usage},
    items::StoredItem,
    prune_report::PruneReport,
    removal_plan::{Conversation, RemovalPlan, SpoolTrim},
    session_record::read_session_record,
};

pub(super) async fn carry_out(plan: &RemovalPlan) -> PruneReport {
    let mut report = PruneReport::default();
    for conversation in &plan.conversations {
        report = report.merged(remove_conversation(conversation).await);
    }
    for trim in &plan.spools {
        report = report.merged(trim_spools(trim).await);
    }
    plan.runs
        .iter()
        .filter_map(remove_run)
        .map(PruneReport::for_run)
        .fold(report, PruneReport::merged)
}

async fn remove_conversation(conversation: &Conversation) -> PruneReport {
    let Some(_lock) = lock_if_still_unused(conversation).await else {
        return PruneReport::default();
    };
    let parent = match &conversation.parent {
        Some(parent) => match remove_item(&parent.item) {
            Some(bytes) => PruneReport::for_session(bytes),
            None => return PruneReport::default(),
        },
        None => PruneReport::default(),
    };
    conversation
        .children
        .iter()
        .filter_map(|child| {
            let _lock = lock_unused(&child.item.db_path)?;
            remove_item(&child.item)
        })
        .map(PruneReport::for_child_session)
        .fold(parent, PruneReport::merged)
}

async fn trim_spools(trim: &SpoolTrim) -> PruneReport {
    let Some(_lock) = lock_if_still_unused(&trim.conversation).await else {
        return PruneReport::default();
    };
    trim.files
        .iter()
        .filter_map(|file| remove_file(&file.path))
        .map(PruneReport::for_spool)
        .fold(PruneReport::default(), PruneReport::merged)
}

fn remove_run(run: &StoredItem) -> Option<u64> {
    let _lock = lock_unused(&run.db_path)?;
    if db_modified_ms(&run.db_path) > run.last_used_ms {
        return None;
    }
    remove_item(run)
}

async fn lock_if_still_unused(conversation: &Conversation) -> Option<LockFile> {
    let lock = lock_unused(&conversation.db_path)?;
    let parent_is_unchanged = match &conversation.parent {
        Some(parent) => is_unchanged(&parent.item).await,
        None => matches!(conversation.db_path.try_exists(), Ok(false)),
    };
    if !parent_is_unchanged {
        return None;
    }
    for child in &conversation.children {
        let _child_lock = lock_unused(&child.item.db_path)?;
        if !is_unchanged(&child.item).await {
            return None;
        }
    }
    Some(lock)
}

async fn is_unchanged(item: &StoredItem) -> bool {
    read_session_record(&item.db_path).await.last_used_ms <= item.last_used_ms
}

fn lock_unused(db_path: &Path) -> Option<LockFile> {
    let lock = LockFile::try_acquire(database_use_lock(db_path))
        .ok()
        .flatten()?;
    (!LockFile::is_held(&database_access_lock(db_path))).then_some(lock)
}

fn remove_item(item: &StoredItem) -> Option<u64> {
    let held_lock_file = database_use_lock(&item.db_path);
    let output_bytes = remove_directory(&item.item_dir);
    let database_bytes = remove_file(&item.db_path)?;
    Some(
        db_sidecar_paths(&item.db_path)
            .iter()
            .filter(|path| **path != held_lock_file)
            .filter_map(|path| remove_file(path))
            .fold(
                output_bytes.saturating_add(database_bytes),
                u64::saturating_add,
            ),
    )
}

fn remove_directory(path: &Path) -> u64 {
    let bytes = directory_usage(path).bytes;
    fs::remove_dir_all(path).map_or(0, |()| bytes)
}

fn remove_file(path: &Path) -> Option<u64> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    fs::remove_file(path).ok()?;
    Some(metadata.len())
}

pub(super) fn clear_directory_contents(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .map(|path| {
            let bytes = directory_usage(&path).bytes;
            let removed = if path.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
            removed.map_or(0, |()| bytes)
        })
        .fold(0, u64::saturating_add)
}

pub(super) async fn compact_database(path: &Path) {
    let Some(mut db) = connect_existing_raw(path).await else {
        return;
    };
    incremental_vacuum(&mut db, SQLITE_INCREMENTAL_VACUUM_PAGES).await;
    checkpoint_wal_truncate(&mut db).await;
}
