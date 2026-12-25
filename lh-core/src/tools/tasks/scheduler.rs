use std::{future::Future, pin::Pin, sync::Arc};

use crate::{
    configuration::ConfigurationKey,
    session_debug_log::DebugEventKind,
    session_events::{SessionEvent, TaskDisposition, TaskId, TaskState},
    store::TimestampMs,
    tools::{
        CommandStart, OwnedBashRequest, RawExit,
        results::{OutputFileReference, OutputSpool},
    },
};

use super::{
    completion,
    error::BackgroundTaskError,
    keys::{BackgroundMaxConcurrentKey, DEFAULT_MAX_CONCURRENT},
    registry::{LiveTask, TaskRegistry, current_timestamp, location_name},
    store::TaskRecord,
};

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
    pub failure: Option<RawExit>,
}

impl TaskRegistry {
    fn max_concurrent(&self) -> u32 {
        let configuration = self.configuration.get();
        configuration
            .resolved_text(BackgroundMaxConcurrentKey::NAME)
            .and_then(BackgroundMaxConcurrentKey::parse)
            .unwrap_or(DEFAULT_MAX_CONCURRENT)
    }

    fn waited_for_a_slot(&self, task_id: &TaskId) -> bool {
        self.live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(task_id)
            .is_some_and(|entry| entry.state == TaskState::Queued)
    }

    fn running_background_count(&self) -> u32 {
        self.live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .filter(|entry| !entry.foreground && entry.control.is_some())
            .count() as u32
    }

    pub async fn start_background(
        self: &Arc<Self>,
        start: TaskStart,
    ) -> Result<BackgroundStart, BackgroundTaskError> {
        let (spool_path, recorded, id) = self.spool_paths(&start.task_id);
        let spool = OutputSpool::create(&spool_path).ok();
        let output_file = match &spool {
            Some(_) => self
                .register_output(&id, &recorded, 0, start.now)
                .await
                .ok(),
            None => None,
        };
        let mut request = start.request;
        let (session_interrupt, session_cancel) = self.session_lifetime_signals();
        request.interrupt = session_interrupt;
        request.cancel = session_cancel;
        request.spool_path = spool_path;
        request.spool = spool;
        let queued = self.running_background_count() >= self.max_concurrent();
        let state = if queued {
            TaskState::Queued
        } else {
            TaskState::Running
        };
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
        self.live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(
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
                    stop: None,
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
            self.queue
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push_back(start.task_id.clone());
            return Ok(BackgroundStart {
                task_id: start.task_id,
                state,
                output_file,
                failure: None,
            });
        }
        self.dispatch(start.task_id, request).await
    }

    async fn dispatch(
        self: &Arc<Self>,
        task_id: TaskId,
        request: OwnedBashRequest,
    ) -> Result<BackgroundStart, BackgroundTaskError> {
        let output_file = self.output_reference(&task_id);
        match self.executor.spawn(request).await {
            CommandStart::Failed(run) if self.waited_for_a_slot(&task_id) => {
                completion::finish(Arc::clone(self), task_id.clone(), run).await;
                Ok(BackgroundStart {
                    task_id,
                    state: TaskState::Failed,
                    output_file,
                    failure: None,
                })
            }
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
            CommandStart::Running {
                control,
                completion,
            } => {
                let summary = {
                    let mut live = self
                        .live
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    let entry =
                        live.get_mut(&task_id)
                            .ok_or_else(|| BackgroundTaskError::UnknownTask {
                                task_id: task_id.clone(),
                            })?;
                    if entry.stop.is_some() {
                        control.kill();
                    }
                    entry.control = Some(control);
                    entry.state = TaskState::Running;
                    entry.pending = None;
                    entry.summary(&task_id)
                };
                self.store
                    .set_state(
                        &task_id,
                        TaskState::Running,
                        None,
                        Some(current_timestamp()),
                        None,
                    )
                    .await?;
                self.events.emit(SessionEvent::BackgroundTaskUpdated {
                    task: summary.clone(),
                });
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
            RawExit::Denied { .. } | RawExit::Interrupted { started: false } => {
                TaskState::Interrupted
            }
            _ => TaskState::Failed,
        };
        self.live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(task_id);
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

    pub(crate) async fn admit_next_queued(self: &Arc<Self>) {
        if self.is_shutting_down() {
            return;
        }
        while self.running_background_count() < self.max_concurrent() {
            let next = self
                .queue
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .pop_front();
            let Some(task_id) = next else { break };
            let pending = self
                .live
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get_mut(&task_id)
                .and_then(|entry| entry.pending.take());
            let Some(request) = pending else { continue };
            let registry = Arc::clone(self);
            let _ = registry.dispatch_boxed(task_id, request).await;
        }
    }

    fn dispatch_boxed(
        self: &Arc<Self>,
        task_id: TaskId,
        request: OwnedBashRequest,
    ) -> Pin<Box<dyn Future<Output = Result<BackgroundStart, BackgroundTaskError>> + Send + '_>>
    {
        Box::pin(self.dispatch(task_id, request))
    }
}
