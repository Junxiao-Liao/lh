use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio_util::sync::CancellationToken;

use crate::{
    configuration::{ConfigurationKey, SharedConfiguration},
    input_admission::InputAdmission,
    project_state::{project_state_paths, session_output_file, session_output_recorded_path},
    session_debug_log::{DebugEventKind, SessionDebugLog},
    session_events::{EventSink, TaskDisposition, TaskId, TaskState, TaskSummary},
    store::{SessionDatabase, TimestampMs},
    tools::{
        BashExecutor, ExecutionLocation, OwnedBashRequest, RawExit, TaskControl,
        results::{
            ByteCount, OutputFile, OutputFileId, OutputFileReference, OutputFiles, OutputRecorder,
        },
    },
};

use super::{
    completion,
    error::BackgroundTaskError,
    keys::{BackgroundStallSecondsKey, ForegroundStopSecondsKey},
    notification, stall,
    store::TaskStore,
    watchdog,
};

pub(crate) fn current_timestamp() -> TimestampMs {
    TimestampMs(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_millis() as i64),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskStop {
    ByUser,
    WithSession,
}

pub(crate) struct LiveTask {
    pub(crate) command: String,
    pub(crate) description: Option<String>,
    pub(crate) disposition: TaskDisposition,
    pub(crate) state: TaskState,
    pub(crate) control: Option<TaskControl>,
    pub(crate) pending: Option<OwnedBashRequest>,
    pub(crate) output_file_id: Option<OutputFileId>,
    pub(crate) output_path: Option<String>,
    pub(crate) foreground: bool,
    pub(crate) stop: Option<TaskStop>,
    pub(crate) stall_notified: bool,
}

impl LiveTask {
    pub(super) fn label(&self) -> String {
        self.description
            .clone()
            .unwrap_or_else(|| self.command.clone())
    }

    pub(super) fn summary(&self, task_id: &TaskId) -> TaskSummary {
        TaskSummary {
            task_id: task_id.clone(),
            label: self.label(),
            disposition: self.disposition,
            state: self.state,
            exit_code: None,
        }
    }
}

pub struct TaskRegistry {
    pub(super) executor: Arc<dyn BashExecutor>,
    pub(super) store: TaskStore,
    pub(super) output: OutputRecorder,
    output_files: OutputFiles,
    admission: InputAdmission,
    pub(super) events: Arc<dyn EventSink>,
    pub(super) configuration: SharedConfiguration,
    pub(super) workspace_root: PathBuf,
    session_id: String,
    pub(super) live: Mutex<HashMap<TaskId, LiveTask>>,
    pub(super) queue: Mutex<VecDeque<TaskId>>,
    watchdog_running: AtomicBool,
    shutting_down: AtomicBool,
    session_interrupt: Arc<AtomicBool>,
    session_cancel: CancellationToken,
    pub(super) debug_log: Arc<SessionDebugLog>,
}

impl TaskRegistry {
    pub fn new(
        database: &SessionDatabase,
        workspace_root: &std::path::Path,
        session_id: &str,
        executor: Arc<dyn BashExecutor>,
        events: Arc<dyn EventSink>,
        configuration: SharedConfiguration,
    ) -> Self {
        Self {
            executor,
            store: TaskStore::new(database),
            output: OutputRecorder::new(database),
            output_files: OutputFiles::new(database),
            admission: InputAdmission::new(database),
            events,
            configuration,
            workspace_root: workspace_root.to_path_buf(),
            session_id: session_id.to_owned(),
            live: Mutex::new(HashMap::new()),
            queue: Mutex::new(VecDeque::new()),
            watchdog_running: AtomicBool::new(false),
            shutting_down: AtomicBool::new(false),
            session_interrupt: Arc::new(AtomicBool::new(false)),
            session_cancel: CancellationToken::new(),
            debug_log: SessionDebugLog::noop(),
        }
    }

    pub fn with_debug_log(mut self, debug_log: Arc<SessionDebugLog>) -> Self {
        self.debug_log = debug_log;
        self
    }

    pub(crate) fn debug_log(&self) -> &SessionDebugLog {
        &self.debug_log
    }

    pub fn location(&self) -> ExecutionLocation {
        self.executor.location()
    }

    pub async fn review(&self, request: &crate::tools::BashRequest<'_>) -> Option<String> {
        self.executor.review(request).await
    }

    pub async fn reconcile_interrupted(
        &self,
        now: TimestampMs,
    ) -> Result<usize, BackgroundTaskError> {
        let count = self.store.reconcile_interrupted(now).await?;
        if count > 0 {
            self.debug_log.record(
                now,
                DebugEventKind::TaskLifecycle {
                    task_id: format!("reconciled:{count}"),
                    disposition: "background".to_owned(),
                    phase: "reconciled".to_owned(),
                    exit_code: None,
                    location: Some(location_name(self.location()).to_owned()),
                },
            );
        }
        Ok(count)
    }

    pub async fn active(&self) -> Result<Vec<TaskSummary>, BackgroundTaskError> {
        Ok(self
            .store
            .active()
            .await?
            .into_iter()
            .map(|record| record.summary())
            .collect())
    }

    pub fn stall_threshold(&self) -> Duration {
        let configuration = self.configuration.get();
        let seconds = configuration
            .resolved_text(BackgroundStallSecondsKey::NAME)
            .and_then(BackgroundStallSecondsKey::parse)
            .unwrap_or(super::keys::DEFAULT_STALL_SECONDS);
        Duration::from_secs(u64::from(seconds))
    }

    pub fn foreground_limit(&self) -> Duration {
        let configuration = self.configuration.get();
        let seconds = configuration
            .resolved_text(ForegroundStopSecondsKey::NAME)
            .and_then(ForegroundStopSecondsKey::parse)
            .unwrap_or(super::keys::DEFAULT_FOREGROUND_STOP_SECONDS);
        Duration::from_secs(u64::from(seconds))
    }

    pub(super) fn spool_paths(&self, task_id: &TaskId) -> (PathBuf, String, OutputFileId) {
        let stem = task_id.as_str().to_owned();
        let file_name = format!("{stem}.log");
        let path = session_output_file(&self.workspace_root, &self.session_id, &file_name);
        let recorded = session_output_recorded_path(&self.session_id, &file_name);
        (path, recorded, OutputFileId::trusted(stem))
    }

    pub(super) fn readable_output_path(&self, recorded: &str) -> String {
        project_state_paths(&self.workspace_root)
            .resolve_recorded_path(recorded)
            .to_string_lossy()
            .into_owned()
    }

    pub(super) fn output_reference(&self, task_id: &TaskId) -> Option<OutputFileReference> {
        self.live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(task_id)
            .and_then(|entry| {
                entry.output_file_id.clone().map(|id| OutputFileReference {
                    output_file_id: id,
                    path: entry.output_path.clone().unwrap_or_default(),
                })
            })
    }

    pub(super) async fn register_output(
        &self,
        id: &OutputFileId,
        recorded: &str,
        bytes: i64,
        now: TimestampMs,
    ) -> Result<OutputFileReference, BackgroundTaskError> {
        let file = OutputFile {
            id: id.clone(),
            path: recorded.to_owned(),
            byte_count: ByteCount(bytes),
            created_at: now,
        };
        self.output.record(&file).await?;
        Ok(OutputFileReference {
            output_file_id: file.id,
            path: file.path,
        })
    }

    pub(crate) async fn update_output_bytes(
        &self,
        id: &OutputFileId,
        bytes: i64,
    ) -> Result<(), BackgroundTaskError> {
        self.output_files.update_byte_count(id, bytes).await?;
        Ok(())
    }

    pub(super) fn session_lifetime_signals(&self) -> (Arc<AtomicBool>, CancellationToken) {
        (
            Arc::clone(&self.session_interrupt),
            self.session_cancel.child_token(),
        )
    }

    pub async fn terminate_active_for_interrupt(&self, now: TimestampMs) {
        self.terminate_active(now, false).await;
    }

    pub async fn shutdown(&self, now: TimestampMs) {
        self.terminate_active(now, true).await;
    }

    async fn terminate_active(&self, now: TimestampMs, permanent: bool) {
        if permanent {
            self.shutting_down.store(true, Ordering::Relaxed);
            self.session_interrupt.store(true, Ordering::Relaxed);
            self.session_cancel.cancel();
        }
        let queued: Vec<TaskId> = if permanent {
            self.queue
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .drain(..)
                .collect()
        } else {
            Vec::new()
        };
        {
            let mut live = self
                .live
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for entry in live.values_mut() {
                if !permanent && !entry.foreground {
                    continue;
                }
                entry.stop = Some(TaskStop::WithSession);
                if let Some(control) = &entry.control {
                    control.kill();
                }
            }
        }
        for task_id in queued {
            self.live
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&task_id);
            let _ = self
                .store
                .set_state(&task_id, TaskState::Interrupted, None, None, Some(now))
                .await;
        }
    }

    pub async fn stop_for_user(self: &Arc<Self>, task_id: &TaskId) {
        let waits_for_a_slot = {
            let mut live = self
                .live
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(entry) = live.get_mut(task_id) else {
                return;
            };
            entry.stop = Some(TaskStop::ByUser);
            if let Some(control) = &entry.control {
                control.kill();
            }
            entry.pending.take().is_some()
        };
        if waits_for_a_slot {
            completion::finish(
                Arc::clone(self),
                task_id.clone(),
                completion::run_without_output(RawExit::Interrupted { started: false }),
            )
            .await;
        }
    }

    pub(crate) fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::Relaxed)
    }

    pub(crate) fn take_live(&self, task_id: &TaskId) -> Option<LiveTask> {
        self.live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(task_id)
    }

    pub(crate) fn events(&self) -> &Arc<dyn EventSink> {
        &self.events
    }

    pub(crate) async fn admit_notification(
        &self,
        text: &str,
        now: TimestampMs,
    ) -> Result<(), BackgroundTaskError> {
        let payload = serde_json::to_string(text)
            .map_err(|source| BackgroundTaskError::PayloadEncode { source })?;
        self.admission.admit(&payload, now).await?;
        Ok(())
    }

    pub(crate) fn store_handle(&self) -> &TaskStore {
        &self.store
    }

    pub(super) fn ensure_watchdog(self: &Arc<Self>) {
        if self.watchdog_running.swap(true, Ordering::Relaxed) {
            return;
        }
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            watchdog::run(weak).await;
        });
    }

    pub(crate) fn watchdog_finished(&self) {
        self.watchdog_running.store(false, Ordering::Relaxed);
    }

    pub(crate) fn has_running_background(&self) -> bool {
        self.live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .any(|entry| !entry.foreground && (entry.control.is_some() || entry.pending.is_some()))
    }

    pub(crate) fn stall_notices(&self, threshold: Duration) -> Vec<(TaskSummary, String)> {
        let mut notices = Vec::new();
        let mut live = self
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (task_id, entry) in live.iter_mut() {
            if entry.foreground || entry.control.is_none() {
                continue;
            }
            let Some(control) = &entry.control else {
                continue;
            };
            let snapshot = control.snapshot();
            let tail = String::from_utf8_lossy(&snapshot.window);
            if stall::earns_stall_notice(
                entry.disposition,
                snapshot.last_write.elapsed(),
                threshold,
                &tail,
                entry.stall_notified,
            ) {
                entry.stall_notified = true;
                let label = entry.label();
                notices.push((
                    entry.summary(task_id),
                    notification::stall_notification(task_id.as_str(), &label, &snapshot.window),
                ));
            }
        }
        notices
    }

    pub(crate) async fn mark_stall_notified(
        &self,
        task_id: &TaskId,
    ) -> Result<(), BackgroundTaskError> {
        self.store.mark_stall_notified(task_id).await
    }
}

pub(super) fn location_name(location: ExecutionLocation) -> &'static str {
    match location {
        ExecutionLocation::Host => "host",
        ExecutionLocation::Sandbox => "sandbox",
    }
}

impl Drop for TaskRegistry {
    fn drop(&mut self) {
        self.session_interrupt.store(true, Ordering::Relaxed);
        self.session_cancel.cancel();
        let live = self
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for entry in live.values() {
            if let Some(control) = &entry.control {
                control.kill();
            }
        }
    }
}
