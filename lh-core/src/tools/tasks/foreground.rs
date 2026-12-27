use std::sync::Arc;

use tokio::sync::oneshot;

use crate::{
    session_debug_log::DebugEventKind,
    session_events::{SessionEvent, TaskDisposition, TaskId, TaskState},
    store::TimestampMs,
    tools::{CommandStart, OwnedBashRequest, RawRun, TaskControl, results::OutputFileReference},
};

use super::{
    completion,
    error::BackgroundTaskError,
    registry::{LiveTask, TaskRegistry, location_name},
    scheduler::BackgroundStart,
    store::TaskRecord,
};

pub struct ForegroundStart {
    pub task_id: TaskId,
    pub command: String,
    pub request: OwnedBashRequest,
}

pub struct ForegroundHandle {
    pub control: Option<TaskControl>,
    pub completion: oneshot::Receiver<RawRun>,
}

impl TaskRegistry {
    pub async fn start_foreground(
        &self,
        start: ForegroundStart,
    ) -> Result<ForegroundHandle, BackgroundTaskError> {
        let (spool_path, _, _) = self.spool_paths(&start.task_id);
        let mut request = start.request;
        let (session_interrupt, session_cancel) = self.session_lifetime_signals();
        request.interrupt = session_interrupt;
        request.cancel = session_cancel;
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
            CommandStart::Running {
                control,
                completion,
            } => {
                self.live
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(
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
                            stop: None,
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

    pub async fn release_foreground(
        &self,
        task_id: &TaskId,
        run: &mut RawRun,
        now: TimestampMs,
    ) -> Option<OutputFileReference> {
        self.live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(task_id);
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

    pub async fn detach_foreground(
        self: &Arc<Self>,
        task_id: &TaskId,
        completion: oneshot::Receiver<RawRun>,
        now: TimestampMs,
    ) -> Result<BackgroundStart, BackgroundTaskError> {
        let (control, record) = {
            let mut live = self
                .live
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let entry = live
                .get_mut(task_id)
                .ok_or_else(|| BackgroundTaskError::UnknownTask {
                    task_id: task_id.clone(),
                })?;
            entry.foreground = false;
            entry.disposition = TaskDisposition::Background;
            let control =
                entry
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
            let mut live = self
                .live
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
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

    pub fn background_foreground_command(&self) -> bool {
        let live = self
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
}
