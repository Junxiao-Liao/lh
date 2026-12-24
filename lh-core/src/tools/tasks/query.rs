use std::{
    fs::File,
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::Path,
};

use crate::{
    session_events::TaskId,
    tools::results::{DEFAULT_OUTPUT_LIMITS, OutputFileId, OutputFileReference},
};

use super::{error::BackgroundTaskError, registry::TaskRegistry, store::TaskRecord};

pub struct TaskQuery {
    pub record: TaskRecord,
    pub output: Option<String>,
    pub next_cursor: u64,
    pub output_file: Option<OutputFileReference>,
    pub output_unavailable: bool,
}

impl TaskRegistry {
    pub async fn query(
        &self,
        task_id: &TaskId,
        cursor: u64,
    ) -> Result<TaskQuery, BackgroundTaskError> {
        let record =
            self.store
                .task(task_id)
                .await?
                .ok_or_else(|| BackgroundTaskError::UnknownTask {
                    task_id: task_id.clone(),
                })?;
        let output_file = record.output_path.as_ref().map(|path| OutputFileReference {
            output_file_id: OutputFileId::trusted(task_id.as_str().to_owned()),
            path: path.clone(),
        });
        let spool_path = record.output_path.as_ref().map(|path| {
            crate::project_state::project_state_paths(&self.workspace_root)
                .resolve_recorded_path(path)
        });
        let spool_slice = match spool_path {
            Some(path) => {
                let limit = DEFAULT_OUTPUT_LIMITS.max_bytes;
                tokio::task::spawn_blocking(move || read_spool_slice(&path, cursor, limit))
                    .await
                    .ok()
                    .flatten()
            }
            None => None,
        };
        let mut output = None;
        let mut next_cursor = cursor;
        let mut output_unavailable = false;
        match spool_slice {
            Some((text, next)) => {
                output = Some(text);
                next_cursor = next;
            }
            None => {
                let control = self
                    .live
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .get(task_id)
                    .and_then(|entry| entry.control.clone());
                if let Some(control) = control {
                    let snapshot = control.snapshot();
                    output = Some(String::from_utf8_lossy(&snapshot.window).into_owned());
                    next_cursor = snapshot.total_bytes;
                    output_unavailable = snapshot.spool_failed;
                } else {
                    output_unavailable = record.state.is_active();
                }
            }
        }
        Ok(TaskQuery {
            record,
            output,
            next_cursor,
            output_file,
            output_unavailable,
        })
    }
}

fn read_spool_slice(path: &Path, cursor: u64, max_bytes: u64) -> Option<(String, u64)> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(_) => {
            if path.exists() {
                return Some((String::new(), 0));
            }
            return None;
        }
    };
    let file_len = file.metadata().map_or(0, |meta| meta.len());
    let start = cursor.min(file_len);
    if start >= file_len {
        return Some((String::new(), file_len));
    }
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Some((String::new(), 0));
    }
    let capacity = (file_len - start).min(max_bytes) as usize;
    let mut buffer = Vec::with_capacity(capacity);
    let _ = file.take(max_bytes).read_to_end(&mut buffer);
    let next_cursor = start + buffer.len() as u64;
    Some((String::from_utf8_lossy(&buffer).into_owned(), next_cursor))
}
