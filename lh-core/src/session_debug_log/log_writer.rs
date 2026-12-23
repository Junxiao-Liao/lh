use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use rust_i18n::t;

use crate::{
    configuration::SharedConfiguration,
    project_state::session_directory,
    session_events::{EventSink, SessionEvent},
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

const WRITER_BUFFER_BYTES: usize = 16 * 1024;
const FLUSH_INTERVAL: Duration = Duration::from_millis(250);

struct WriterState {
    dir_created: bool,
    writer: Option<BufWriter<File>>,
    current_bytes: u64,
    last_flush: Instant,
    known_rotated_indices: Option<Vec<u32>>,
}

impl WriterState {
    fn new() -> Self {
        Self {
            dir_created: false,
            writer: None,
            current_bytes: 0,
            last_flush: Instant::now(),
            known_rotated_indices: None,
        }
    }
}

pub struct SessionDebugLog {
    session_id: String,
    output_dir: Option<PathBuf>,
    configuration: Option<SharedConfiguration>,
    fallback_bounds: RotationBounds,
    state: Mutex<WriterState>,
    event_sink: Mutex<Option<Arc<dyn EventSink>>>,
    failure_reported: AtomicBool,
}

impl SessionDebugLog {
    pub fn new(
        workspace_root: &Path,
        session_id: impl Into<String>,
        configuration: SharedConfiguration,
    ) -> Arc<Self> {
        let session_id = session_id.into();
        let output_dir = session_directory(workspace_root, &session_id);
        Arc::new(Self {
            session_id,
            output_dir: Some(output_dir),
            configuration: Some(configuration),
            fallback_bounds: RotationBounds {
                max_bytes: DEFAULT_MAX_BYTES,
                max_files: DEFAULT_MAX_FILES,
            },
            state: Mutex::new(WriterState::new()),
            event_sink: Mutex::new(None),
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
            state: Mutex::new(WriterState::new()),
            event_sink: Mutex::new(None),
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
            state: Mutex::new(WriterState::new()),
            event_sink: Mutex::new(None),
            failure_reported: AtomicBool::new(false),
        })
    }

    pub fn set_event_sink(&self, sink: Arc<dyn EventSink>) {
        *self
            .event_sink
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(sink);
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
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Err(error) = append_line(output_dir, &mut state, &line, bounds) {
            state.writer = None;
            state.dir_created = false;
            if !self.failure_reported.swap(true, Ordering::Relaxed)
                && let Some(sink) = self
                    .event_sink
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clone()
            {
                sink.emit(SessionEvent::Diagnostic {
                    source: "debug_log".to_owned(),
                    message: t!(
                        WRITE_FAILED,
                        path = active_log_path(output_dir).display(),
                        error = error
                    )
                    .to_string(),
                });
            }
        }
    }

    pub fn flush(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(writer) = state.writer.as_mut() {
            let _ = writer.flush();
            state.last_flush = Instant::now();
        }
    }

    fn bounds(&self) -> RotationBounds {
        match &self.configuration {
            Some(configuration) => resolve_bounds(&configuration.get()),
            None => self.fallback_bounds,
        }
    }
}

impl Drop for SessionDebugLog {
    fn drop(&mut self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(mut writer) = state.writer.take() {
            let _ = writer.flush();
        }
    }
}

fn append_line(
    output_dir: &Path,
    state: &mut WriterState,
    line: &str,
    bounds: RotationBounds,
) -> io::Result<()> {
    if !state.dir_created {
        fs::create_dir_all(output_dir)?;
        state.dir_created = true;
    }
    let active_path = active_log_path(output_dir);
    if state.writer.is_none() {
        let current_bytes = match fs::metadata(&active_path) {
            Ok(metadata) => metadata.len(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
            Err(error) => return Err(error),
        };
        state.current_bytes = current_bytes;
    }
    let incoming = line.len() as u64;
    if needs_rotation(state.current_bytes, incoming, bounds) {
        if let Some(mut writer) = state.writer.take() {
            let _ = writer.flush();
        }
        let indices = match state.known_rotated_indices.take() {
            Some(indices) => indices,
            None => existing_rotated_indices(output_dir)?,
        };
        for step in plan_rotation(output_dir, bounds, &indices) {
            apply_step(&step)?;
        }
        state.known_rotated_indices = Some(indices_after_rotation(bounds, &indices));
        state.current_bytes = 0;
    }
    if state.writer.is_none() {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&active_path)?;
        state.writer = Some(BufWriter::with_capacity(WRITER_BUFFER_BYTES, file));
        state.last_flush = Instant::now();
    }
    if let Some(writer) = state.writer.as_mut() {
        writer.write_all(line.as_bytes())?;
        state.current_bytes = state.current_bytes.saturating_add(incoming);
        if state.last_flush.elapsed() >= FLUSH_INTERVAL {
            writer.flush()?;
            state.last_flush = Instant::now();
        }
    }
    Ok(())
}

fn indices_after_rotation(bounds: RotationBounds, existing: &[u32]) -> Vec<u32> {
    if bounds.max_files == 0 {
        return Vec::new();
    }
    let mut next: Vec<u32> = existing
        .iter()
        .copied()
        .filter(|index| *index < bounds.max_files)
        .map(|index| index + 1)
        .collect();
    next.push(1);
    next.sort_unstable();
    next.dedup();
    next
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
