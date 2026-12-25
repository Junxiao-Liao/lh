use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use fs4::fs_std::FileExt;
use serde::{Deserialize, Serialize};

use crate::project_state::current_user_state_roots;

use super::platform::current_terminal_session;

const RECORD_EXTENSION: &str = "json";

#[derive(Debug, Deserialize, Serialize)]
pub(super) struct RecordedTree {
    pub(super) leader: u32,
    pub(super) started_at_seconds: u64,
    pub(super) session: Option<u32>,
}

pub(super) struct ProcessRecord {
    path: PathBuf,
    file: File,
}

impl ProcessRecord {
    pub(super) fn create(leader: u32) -> io::Result<Self> {
        let started_at_seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        let content = serde_json::to_vec(&RecordedTree {
            leader,
            started_at_seconds,
            session: current_terminal_session(),
        })?;
        let directory = current_user_state_roots().host_processes_dir();
        fs::create_dir_all(&directory)?;
        let path = directory
            .join(uuid::Uuid::new_v4().simple().to_string())
            .with_extension(RECORD_EXTENSION);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)?;
        let mut record = Self { path, file };
        record.file.lock_exclusive()?;
        record.file.write_all(&content)?;
        Ok(record)
    }

    pub(super) fn without_owner() -> Vec<(RecordedTree, Self)> {
        fs::read_dir(current_user_state_roots().host_processes_dir())
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == RECORD_EXTENSION)
            })
            .filter_map(take_over)
            .collect()
    }
}

impl Drop for ProcessRecord {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = FileExt::unlock(&self.file);
    }
}

fn take_over(path: PathBuf) -> Option<(RecordedTree, ProcessRecord)> {
    let mut file = OpenOptions::new().read(true).write(true).open(&path).ok()?;
    if !matches!(file.try_lock_exclusive(), Ok(true)) {
        return None;
    }
    let mut content = String::new();
    file.read_to_string(&mut content).ok()?;
    if content.is_empty() {
        return None;
    }
    let record = ProcessRecord { path, file };
    serde_json::from_str(&content)
        .ok()
        .map(|recorded| (recorded, record))
}
