//! Event-driven synchronous JSONL debug log writer for a single session.
//! No background thread or task runs when the session is idle. Any I/O failure
//! reports once to stderr and never fails the session turn.

use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use rust_i18n::t;

use crate::{
    configuration::SharedConfiguration,
    project_state::session_output_directory,
    store::TimestampMs,
};

use super::{
    file_rotation::{
        RotationBounds, RotationStep, active_log_path, needs_rotation, parse_rotated_index,
        plan_rotation,
    },
    keys::{DEFAULT_MAX_BYTES, DEFAULT_MAX_FILES, resolve_bounds},
    log_events::{DebugEvent, DebugEventKind, encode_event_line},
    strings::WRITE_FAILED,
};

pub struct SessionDebugLog {
    session_id: String,
    output_dir: Option<PathBuf>,
    configuration: Option<SharedConfiguration>,
    fallback_bounds: RotationBounds,
    write_lock: Mutex<()>,
    failure_reported: AtomicBool,
}

impl SessionDebugLog {
    pub fn new(
        workspace_root: &Path,
        session_id: impl Into<String>,
        configuration: SharedConfiguration,
    ) -> Arc<Self> {
        let session_id = session_id.into();
        let output_dir = session_output_directory(workspace_root, &session_id);
        Arc::new(Self {
            session_id,
            output_dir: Some(output_dir),
            configuration: Some(configuration),
            fallback_bounds: RotationBounds {
                max_bytes: DEFAULT_MAX_BYTES,
                max_files: DEFAULT_MAX_FILES,
            },
            write_lock: Mutex::new(()),
            failure_reported: AtomicBool::new(false),
        })
    }

    pub fn for_directory(
        output_dir: PathBuf,
        session_id: impl Into<String>,
        bounds: RotationBounds,
    ) -> Arc<Self> {
        Arc::new(Self {
            session_id: session_id.into(),
            output_dir: Some(output_dir),
            configuration: None,
            fallback_bounds: bounds,
            write_lock: Mutex::new(()),
            failure_reported: AtomicBool::new(false),
        })
    }

    pub fn noop() -> Arc<Self> {
        Arc::new(Self {
            session_id: String::new(),
            output_dir: None,
            configuration: None,
            fallback_bounds: RotationBounds {
                max_bytes: DEFAULT_MAX_BYTES,
                max_files: DEFAULT_MAX_FILES,
            },
            write_lock: Mutex::new(()),
            failure_reported: AtomicBool::new(false),
        })
    }

    pub fn record(&self, timestamp: TimestampMs, kind: DebugEventKind) {
        let Some(output_dir) = &self.output_dir else {
            return;
        };
        let event = DebugEvent {
            timestamp_ms: timestamp.0,
            session_id: self.session_id.clone(),
            kind: kind.sanitized(),
        };
        let Some(line) = encode_event_line(&event) else {
            return;
        };
        let bounds = self.bounds();
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Err(error) = append_line(output_dir, &line, bounds)
            && !self.failure_reported.swap(true, Ordering::Relaxed)
        {
            eprintln!(
                "{}",
                t!(
                    WRITE_FAILED,
                    path = active_log_path(output_dir).display(),
                    error = error
                )
            );
        }
    }

    fn bounds(&self) -> RotationBounds {
        match &self.configuration {
            Some(configuration) => resolve_bounds(&configuration.get()),
            None => self.fallback_bounds,
        }
    }
}

fn append_line(output_dir: &Path, line: &str, bounds: RotationBounds) -> io::Result<()> {
    fs::create_dir_all(output_dir)?;
    let active_path = active_log_path(output_dir);
    let current_bytes = match fs::metadata(&active_path) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
        Err(error) => return Err(error),
    };
    if needs_rotation(current_bytes, line.len() as u64, bounds) {
        let indices = existing_rotated_indices(output_dir)?;
        for step in plan_rotation(output_dir, bounds, &indices) {
            apply_step(&step)?;
        }
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&active_path)?;
    file.write_all(line.as_bytes())?;
    Ok(())
}

fn existing_rotated_indices(output_dir: &Path) -> io::Result<Vec<u32>> {
    let mut indices = Vec::new();
    for entry in fs::read_dir(output_dir)? {
        let entry = entry?;
        if let Some(name) = entry.file_name().to_str()
            && let Some(index) = parse_rotated_index(name)
        {
            indices.push(index);
        }
    }
    Ok(indices)
}

fn apply_step(step: &RotationStep) -> io::Result<()> {
    match step {
        RotationStep::Remove(path) => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        },
        RotationStep::Rename { from, to } => match fs::rename(from, to) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        },
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "lh-debug-writer-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn write_failure_sets_once_guard_without_failing_caller() {
        let base = temp_dir("fail-once");
        let blocked = base.join("blocked");
        fs::write(&blocked, b"file").unwrap();
        let log = SessionDebugLog::for_directory(
            blocked,
            "s1",
            RotationBounds {
                max_bytes: 1024,
                max_files: 2,
            },
        );
        assert!(!log.failure_reported.load(Ordering::Relaxed));
        log.record(
            TimestampMs(1),
            DebugEventKind::ModeChanged {
                from: "manual".to_owned(),
                to: "auto".to_owned(),
                source: "test".to_owned(),
            },
        );
        assert!(log.failure_reported.load(Ordering::Relaxed));
        log.record(
            TimestampMs(2),
            DebugEventKind::ModeChanged {
                from: "auto".to_owned(),
                to: "yolo".to_owned(),
                source: "test".to_owned(),
            },
        );
        assert!(log.failure_reported.load(Ordering::Relaxed));
        let _ = fs::remove_dir_all(base);
    }
}
