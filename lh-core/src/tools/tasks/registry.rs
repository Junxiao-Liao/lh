//! The live background-task registry: one per session, owned by the engine.
//! It starts commands through the executor seam, keeps a reachable handle for
//! every running foreground call so Ctrl+B can detach it without a restart,
//! records background tasks durably, queues excess starts under the configured
//! cap, and hands finished tasks to the completion path. The process is not
//! durable: dropping the registry kills its running commands, and a fresh
//! owner reconciles the records they left active.

use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio::sync::oneshot;

use crate::{
    configuration::{ConfigurationKey, SharedConfiguration},
    input_admission::InputAdmission,
    project_state::{session_output_directory, session_output_recorded_path},
    session_debug_log::{DebugEventKind, SessionDebugLog},
    session_events::{EventSink, SessionEvent, TaskDisposition, TaskId, TaskState, TaskSummary},
    store::{SessionDatabase, TimestampMs},
    tools::{
        BashExecutor, CommandStart, ExecutionLocation, OwnedBashRequest, RawExit, RawRun,
        TaskControl,
        results::{
            ByteCount, OutputFile, OutputFileId, OutputFileReference, OutputFiles, OutputRecorder,
            OutputSpool,
        },
    },
};

use super::{
    completion,
    error::BackgroundTaskError,
    keys::{BackgroundMaxConcurrentKey, BackgroundStallSecondsKey},
    notification, stall,
    store::{TaskRecord, TaskStore},
    watchdog,
};

pub fn current_timestamp() -> TimestampMs {
    TimestampMs(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0),
    )
}

/// A foreground call's registration: enough to detach it later, with no
/// durable record until it actually backgrounds.
pub struct ForegroundStart {
    pub task_id: TaskId,
    pub command: String,
    pub request: OwnedBashRequest,
}

pub struct ForegroundHandle {
    /// `None` when the spawn never ran; the completion still yields the run.
    pub control: Option<TaskControl>,
    pub completion: oneshot::Receiver<RawRun>,
}

/// A background or monitor start.
pub struct TaskStart {
    pub task_id: TaskId,
    pub command: String,
    pub description: Option<String>,
    pub disposition: TaskDisposition,
    pub request: OwnedBashRequest,
    pub now: TimestampMs,
}

pub struct BackgroundStart {
    pub task_id: TaskId,
    pub state: TaskState,
    pub output_file: Option<OutputFileReference>,
    /// A spawn that never ran carries its end so the tool reports it directly
    /// instead of admitting a notification for a task that never started.
    pub failure: Option<RawExit>,
}

pub struct TaskQuery {
    pub record: TaskRecord,
    pub output: Option<String>,
    pub next_cursor: u64,
    pub output_file: Option<OutputFileReference>,
    pub output_unavailable: bool,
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
    pub(crate) terminating: bool,
    pub(crate) stall_notified: bool,
}

impl LiveTask {
    fn label(&self) -> String {
        self.description
            .clone()
            .unwrap_or_else(|| self.command.clone())
    }

    fn summary(&self, task_id: &TaskId) -> TaskSummary {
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
    executor: Arc<dyn BashExecutor>,
    store: TaskStore,
    output: OutputRecorder,
    output_files: OutputFiles,
    admission: InputAdmission,
    events: Arc<dyn EventSink>,
    configuration: SharedConfiguration,
    workspace_root: PathBuf,
    session_id: String,
    live: Mutex<HashMap<TaskId, LiveTask>>,
    queue: Mutex<VecDeque<TaskId>>,
    watchdog_running: AtomicBool,
    shutting_down: AtomicBool,
    debug_log: Arc<SessionDebugLog>,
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

    /// The executor's pre-dispatch access review (guest egress), run while the
    /// call's approver is alive and before a background start is queued.
    pub async fn review(&self, request: &crate::tools::BashRequest<'_>) -> Option<String> {
        self.executor.review(request).await
    }

    pub async fn reconcile_interrupted(&self, now: TimestampMs) -> Result<usize, BackgroundTaskError> {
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

    fn max_concurrent(&self) -> u32 {
        let configuration = self.configuration.get();
        configuration
            .resolved_text(BackgroundMaxConcurrentKey::NAME)
            .and_then(BackgroundMaxConcurrentKey::parse)
            .unwrap_or(super::keys::DEFAULT_MAX_CONCURRENT)
    }

    pub fn stall_threshold(&self) -> Duration {
        let configuration = self.configuration.get();
        let seconds = configuration
            .resolved_text(BackgroundStallSecondsKey::NAME)
            .and_then(BackgroundStallSecondsKey::parse)
            .unwrap_or(super::keys::DEFAULT_STALL_SECONDS);
        Duration::from_secs(u64::from(seconds))
    }

    fn spool_paths(&self, task_id: &TaskId) -> (PathBuf, String, OutputFileId) {
        let stem = task_id.as_str().to_owned();
        let file_name = format!("{stem}.log");
        let path = session_output_directory(&self.workspace_root, &self.session_id).join(&file_name);
        let recorded = session_output_recorded_path(&self.session_id, &file_name);
        (path, recorded, OutputFileId::trusted(stem))
    }

    /// Start a foreground call and register its live handle. The caller waits
    /// on the completion receiver or detaches through the control.
    pub async fn start_foreground(
        &self,
        start: ForegroundStart,
    ) -> Result<ForegroundHandle, BackgroundTaskError> {
        let (spool_path, _, _) = self.spool_paths(&start.task_id);
        let mut request = start.request;
        request.spool_path = spool_path;
        match self.executor.spawn(request).await {
            CommandStart::Failed(run) => {
                let (tx, rx) = oneshot::channel();
                let _ = tx.send(run);
                Ok(ForegroundHandle {
                    control: None,
                    completion: rx,
                })
            }
            CommandStart::Running { control, completion } => {
                self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(
                    start.task_id.clone(),
                    LiveTask {
                        command: start.command,
                        description: None,
                        disposition: TaskDisposition::Background,
                        state: TaskState::Running,
                        control: Some(control.clone()),
                        pending: None,
                        output_file_id: None,
                        output_path: None,
                        foreground: true,
                        terminating: false,
                        stall_notified: false,
                    },
                );
                Ok(ForegroundHandle {
                    control: Some(control),
                    completion,
                })
            }
        }
    }

    /// Finish a foreground call that ran to completion: take its spool into an
    /// output-file record and drop the live handle. No durable task record.
    pub async fn release_foreground(
        &self,
        task_id: &TaskId,
        run: &mut RawRun,
        now: TimestampMs,
    ) -> Option<OutputFileReference> {
        self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(task_id);
        let spool = run.spool.take()?;
        let (_, recorded, id) = self.spool_paths(task_id);
        match spool.finish(&self.output, &id, &recorded, now).await {
            Ok(reference) => Some(reference),
            Err(_) => {
                run.spool_failed = true;
                None
            }
        }
    }

    /// Detach a running foreground call into a background task: the process
    /// keeps running, a durable record appears, and the completion watcher
    /// takes over the receiver.
    pub async fn detach_foreground(
        self: &Arc<Self>,
        task_id: &TaskId,
        completion: oneshot::Receiver<RawRun>,
        now: TimestampMs,
    ) -> Result<BackgroundStart, BackgroundTaskError> {
        let (control, record) = {
            let mut live = self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let entry = live.get_mut(task_id).ok_or_else(|| BackgroundTaskError::UnknownTask {
                task_id: task_id.clone(),
            })?;
            entry.foreground = false;
            entry.disposition = TaskDisposition::Background;
            let control = entry
                .control
                .clone()
                .ok_or_else(|| BackgroundTaskError::UnknownTask {
                    task_id: task_id.clone(),
                })?;
            let record = TaskRecord {
                task_id: task_id.clone(),
                command: entry.command.clone(),
                description: None,
                disposition: TaskDisposition::Background,
                state: TaskState::Running,
                output_path: None,
                exit_code: None,
                created_at: now,
                started_at: Some(now),
                ended_at: None,
                stall_notified: false,
            };
            (control, record)
        };
        control.ensure_spool();
        let (_, recorded, id) = self.spool_paths(task_id);
        let output_file = self.register_output(&id, &recorded, 0, now).await.ok();
        let record = TaskRecord {
            output_path: Some(recorded.clone()),
            ..record
        };
        {
            let mut live = self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(entry) = live.get_mut(task_id) {
                entry.output_file_id = Some(id);
                entry.output_path = Some(recorded);
            }
        }
        self.store.record(&record).await?;
        self.events.emit(SessionEvent::BackgroundTaskStarted {
            task: record.summary(),
        });
        self.debug_log.record(
            now,
            DebugEventKind::TaskLifecycle {
                task_id: record.task_id.as_str().to_owned(),
                disposition: record.disposition.as_str().to_owned(),
                phase: "detached".to_owned(),
                exit_code: None,
                location: Some(location_name(self.location()).to_owned()),
            },
        );
        self.ensure_watchdog();
        let registry = Arc::clone(self);
        let task_id = task_id.clone();
        tokio::spawn(async move {
            completion::watch(registry, task_id, completion).await;
        });
        Ok(BackgroundStart {
            task_id: record.task_id,
            state: TaskState::Running,
            output_file,
            failure: None,
        })
    }

    /// Start a background or monitor task: record it, then spawn under the cap
    /// or queue it in admission order.
    pub async fn start_background(
        self: &Arc<Self>,
        start: TaskStart,
    ) -> Result<BackgroundStart, BackgroundTaskError> {
        let (spool_path, recorded, id) = self.spool_paths(&start.task_id);
        let spool = OutputSpool::create(&spool_path).ok();
        let output_file = match &spool {
            Some(_) => self.register_output(&id, &recorded, 0, start.now).await.ok(),
            None => None,
        };
        let mut request = start.request;
        request.spool_path = spool_path;
        request.spool = spool;
        let queued = self.running_background_count() >= self.max_concurrent();
        let state = if queued { TaskState::Queued } else { TaskState::Running };
        let record = TaskRecord {
            task_id: start.task_id.clone(),
            command: start.command.clone(),
            description: start.description.clone(),
            disposition: start.disposition,
            state,
            output_path: Some(recorded.clone()),
            exit_code: None,
            created_at: start.now,
            started_at: if queued { None } else { Some(start.now) },
            ended_at: None,
            stall_notified: false,
        };
        self.store.record(&record).await?;
        self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(
            start.task_id.clone(),
            LiveTask {
                command: start.command,
                description: start.description,
                disposition: start.disposition,
                state,
                control: None,
                pending: None,
                output_file_id: Some(id),
                output_path: Some(recorded),
                foreground: false,
                terminating: false,
                stall_notified: false,
            },
        );
        self.events.emit(SessionEvent::BackgroundTaskStarted {
            task: record.summary(),
        });
        if queued {
            self.debug_log.record(
                start.now,
                DebugEventKind::TaskLifecycle {
                    task_id: start.task_id.as_str().to_owned(),
                    disposition: start.disposition.as_str().to_owned(),
                    phase: "queued".to_owned(),
                    exit_code: None,
                    location: Some(location_name(self.location()).to_owned()),
                },
            );
            if let Some(entry) = self
                .live
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get_mut(&start.task_id)
            {
                entry.pending = Some(request);
            }
            self.queue.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push_back(start.task_id.clone());
            return Ok(BackgroundStart {
                task_id: start.task_id,
                state,
                output_file,
                failure: None,
            });
        }
        self.dispatch(start.task_id, request).await
    }

    /// Spawn a queued or freshly admitted task and attach its watcher.
    async fn dispatch(
        self: &Arc<Self>,
        task_id: TaskId,
        request: OwnedBashRequest,
    ) -> Result<BackgroundStart, BackgroundTaskError> {
        let output_file = self.output_reference(&task_id);
        match self.executor.spawn(request).await {
            CommandStart::Failed(run) => {
                let exit = run.exit;
                self.finish_failed_spawn(&task_id, &exit).await?;
                Ok(BackgroundStart {
                    task_id,
                    state: TaskState::Failed,
                    output_file,
                    failure: Some(exit),
                })
            }
            CommandStart::Running { control, completion } => {
                let summary = {
                    let mut live = self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    let entry = live.get_mut(&task_id).ok_or_else(|| {
                        BackgroundTaskError::UnknownTask {
                            task_id: task_id.clone(),
                        }
                    })?;
                    entry.control = Some(control);
                    entry.state = TaskState::Running;
                    entry.pending = None;
                    entry.summary(&task_id)
                };
                self.store
                    .set_state(&task_id, TaskState::Running, None, Some(current_timestamp()), None)
                    .await?;
                self.events.emit(SessionEvent::BackgroundTaskUpdated { task: summary.clone() });
                self.debug_log.record(
                    current_timestamp(),
                    DebugEventKind::TaskLifecycle {
                        task_id: task_id.as_str().to_owned(),
                        disposition: summary.disposition.as_str().to_owned(),
                        phase: "running".to_owned(),
                        exit_code: None,
                        location: Some(location_name(self.location()).to_owned()),
                    },
                );
                self.ensure_watchdog();
                let registry = Arc::clone(self);
                let watch_id = task_id.clone();
                tokio::spawn(async move {
                    completion::watch(registry, watch_id, completion).await;
                });
                Ok(BackgroundStart {
                    task_id,
                    state: TaskState::Running,
                    output_file,
                    failure: None,
                })
            }
        }
    }

    async fn finish_failed_spawn(
        &self,
        task_id: &TaskId,
        exit: &RawExit,
    ) -> Result<(), BackgroundTaskError> {
        let state = match exit {
            RawExit::Denied { .. } | RawExit::Interrupted { started: false } => TaskState::Interrupted,
            _ => TaskState::Failed,
        };
        self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(task_id);
        self.store
            .set_state(task_id, state, None, None, Some(current_timestamp()))
            .await?;
        if let Some(record) = self.store.task(task_id).await? {
            self.events.emit(SessionEvent::BackgroundTaskCompleted {
                task: record.summary(),
                notification: String::new(),
            });
            self.debug_log.record(
                current_timestamp(),
                DebugEventKind::TaskLifecycle {
                    task_id: task_id.as_str().to_owned(),
                    disposition: record.disposition.as_str().to_owned(),
                    phase: state.as_str().to_owned(),
                    exit_code: None,
                    location: Some(location_name(self.location()).to_owned()),
                },
            );
        }
        if let RawExit::SpawnFailed { source } = exit {
            self.debug_log.record(
                current_timestamp(),
                DebugEventKind::Error {
                    operation: "task_spawn".to_owned(),
                    context: Some(task_id.as_str().to_owned()),
                    message: source.to_string(),
                },
            );
        }
        Ok(())
    }

    fn output_reference(&self, task_id: &TaskId) -> Option<OutputFileReference> {
        self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get(task_id).and_then(|entry| {
            entry.output_file_id.clone().map(|id| OutputFileReference {
                output_file_id: id,
                path: entry.output_path.clone().unwrap_or_default(),
            })
        })
    }

    async fn register_output(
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

    fn running_background_count(&self) -> u32 {
        self.live
            .lock().unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .filter(|entry| !entry.foreground && entry.control.is_some())
            .count() as u32
    }

    /// Ctrl+B: detach the one running foreground command of the active turn.
    pub fn background_foreground_command(&self) -> bool {
        let live = self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        for entry in live.values() {
            if entry.foreground
                && let Some(control) = &entry.control
            {
                control.request_detach();
                return true;
            }
        }
        false
    }

    /// Read a task by ID with the output since a byte cursor. Works after
    /// resume because the record and spool are durable.
    pub async fn query(
        &self,
        task_id: &TaskId,
        cursor: u64,
    ) -> Result<TaskQuery, BackgroundTaskError> {
        let record = self
            .store
            .task(task_id)
            .await?
            .ok_or_else(|| BackgroundTaskError::UnknownTask {
                task_id: task_id.clone(),
            })?;
        let output_file = record.output_path.as_ref().map(|path| OutputFileReference {
            output_file_id: OutputFileId::trusted(task_id.as_str().to_owned()),
            path: path.clone(),
        });
        let spool_path = record
            .output_path
            .as_ref()
            .map(|path| self.workspace_root.join(path));
        let mut output = None;
        let mut next_cursor = cursor;
        let mut output_unavailable = false;
        match spool_path {
            Some(path) if path.exists() => {
                let bytes = std::fs::read(&path).unwrap_or_default();
                let start = (cursor as usize).min(bytes.len());
                let limit = crate::tools::results::DEFAULT_OUTPUT_LIMITS.max_bytes as usize;
                let end = (start + limit).min(bytes.len());
                output = Some(String::from_utf8_lossy(&bytes[start..end]).into_owned());
                next_cursor = end as u64;
            }
            _ => {
                let control = self
                    .live
                    .lock().unwrap_or_else(|poisoned| poisoned.into_inner())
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

    /// Interrupt or session end: kill running tasks and queue, mark their
    /// records interrupted, and suppress completion notifications so an
    /// interrupt never starts a turn by itself.
    pub async fn terminate_all(&self, now: TimestampMs) {
        self.shutting_down.store(true, Ordering::Relaxed);
        let queued: Vec<TaskId> = self.queue.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).drain(..).collect();
        {
            let mut live = self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            for entry in live.values_mut() {
                entry.terminating = true;
                if let Some(control) = &entry.control {
                    control.kill();
                }
            }
        }
        for task_id in queued {
            self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(&task_id);
            let _ = self
                .store
                .set_state(&task_id, TaskState::Interrupted, None, None, Some(now))
                .await;
        }
    }

    pub(crate) fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::Relaxed)
    }

    pub(crate) fn take_live(&self, task_id: &TaskId) -> Option<LiveTask> {
        self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(task_id)
    }

    pub(crate) fn events(&self) -> &Arc<dyn EventSink> {
        &self.events
    }

    /// Admit a notification as a user-message payload, the same durable shape
    /// as typed input, so the turn loop claims it at a boundary.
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

    pub(crate) async fn admit_next_queued(self: &Arc<Self>) {
        if self.is_shutting_down() {
            return;
        }
        while self.running_background_count() < self.max_concurrent() {
            let next = self.queue.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).pop_front();
            let Some(task_id) = next else { break };
            let pending = self
                .live
                .lock().unwrap_or_else(|poisoned| poisoned.into_inner())
                .get_mut(&task_id)
                .and_then(|entry| entry.pending.take());
            let Some(request) = pending else { continue };
            let registry = Arc::clone(self);
            let _ = registry.dispatch_boxed(task_id, request).await;
        }
    }

    /// The queue drainer awaits dispatch through a boxed future: the watcher
    /// it spawns drains the queue in turn, and boxing breaks the otherwise
    /// cyclic `Send` bound between the two recursive async paths.
    fn dispatch_boxed(
        self: &Arc<Self>,
        task_id: TaskId,
        request: OwnedBashRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<BackgroundStart, BackgroundTaskError>> + Send + '_>,
    > {
        Box::pin(self.dispatch(task_id, request))
    }

    fn ensure_watchdog(self: &Arc<Self>) {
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
            .lock().unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .any(|entry| !entry.foreground && entry.control.is_some())
    }

    /// One watchdog pass: collect the tasks that earn a stall notice, latch
    /// their notified flag, and return the notices for admission.
    pub(crate) fn stall_notices(&self, threshold: Duration) -> Vec<(TaskSummary, String)> {
        let mut notices = Vec::new();
        let mut live = self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        for (task_id, entry) in live.iter_mut() {
            if entry.foreground || entry.control.is_none() {
                continue;
            }
            let Some(control) = &entry.control else { continue };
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

    pub(crate) async fn mark_stall_notified(&self, task_id: &TaskId) -> Result<(), BackgroundTaskError> {
        self.store.mark_stall_notified(task_id).await
    }
}

fn location_name(location: ExecutionLocation) -> &'static str {
    match location {
        ExecutionLocation::Host => "host",
        ExecutionLocation::Sandbox => "sandbox",
    }
}

impl Drop for TaskRegistry {
    fn drop(&mut self) {
        let live = self.live.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        for entry in live.values() {
            if let Some(control) = &entry.control {
                control.kill();
            }
        }
    }
}