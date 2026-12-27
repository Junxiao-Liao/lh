use std::{
    fs::File,
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::PathBuf,
};

use rust_i18n::t;

use crate::{
    session_events::TaskId,
    tools::{
        CaptureSnapshot,
        results::{DEFAULT_OUTPUT_LIMITS, OutputFileId, OutputFileReference},
    },
};

use super::{
    error::BackgroundTaskError, registry::TaskRegistry, store::TaskRecord, strings::BYTES_NOT_SAVED,
};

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
        let control = self
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(task_id)
            .and_then(|entry| entry.control.clone());
        let slice = match spool_path {
            Some(path) => read_slice(path, cursor).await?,
            None => None,
        };
        let (output, next_cursor, output_unavailable) = match (slice, control) {
            (Some((text, next)), Some(control)) if text.is_empty() => {
                (output_that_is_not_saved(&control.snapshot()), next, false)
            }
            (Some((text, next)), _) => (Some(text), next, false),
            (None, Some(control)) => {
                let snapshot = control.snapshot();
                let window = String::from_utf8_lossy(&snapshot.window).into_owned();
                (Some(window), snapshot.total_bytes, snapshot.spool_failed)
            }
            (None, None) => (None, cursor, true),
        };
        Ok(TaskQuery {
            record,
            output,
            next_cursor,
            output_file,
            output_unavailable,
        })
    }
}

fn output_that_is_not_saved(snapshot: &CaptureSnapshot) -> Option<String> {
    (snapshot.unsaved_bytes > 0).then(|| {
        format!(
            "{}\n{}",
            t!(BYTES_NOT_SAVED, count = snapshot.unsaved_bytes),
            String::from_utf8_lossy(&snapshot.window)
        )
    })
}

async fn read_slice(
    path: PathBuf,
    cursor: u64,
) -> Result<Option<(String, u64)>, BackgroundTaskError> {
    let read = tokio::task::spawn_blocking(move || match File::open(path) {
        Ok(file) => read_from(file, cursor).map(Some),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    })
    .await
    .unwrap_or_else(|error| Err(std::io::Error::other(error)));
    read.map_err(|source| BackgroundTaskError::OutputUnreadable { source })
}

fn read_from(mut file: File, cursor: u64) -> std::io::Result<(String, u64)> {
    let start = cursor.min(file.metadata()?.len());
    file.seek(SeekFrom::Start(start))?;
    let mut buffer = Vec::new();
    file.take(DEFAULT_OUTPUT_LIMITS.max_bytes)
        .read_to_end(&mut buffer)?;
    let next_cursor = start + buffer.len() as u64;
    Ok((String::from_utf8_lossy(&buffer).into_owned(), next_cursor))
}
