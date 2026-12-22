use rust_i18n::t;
use std::{
    collections::HashMap,
    panic::AssertUnwindSafe,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use futures_util::FutureExt;
use tokio::task::AbortHandle;

use crate::{
    agents::{
        BUILTIN_BACKEND, ChildRunRecord, ChildRunResult, ChildRuns, ChildSpawnError,
        ChildSpawnOutcome, ChildSpawnRequest, ChildSpawner,
    },
    input_admission::InputAdmission,
    session::turn_loop::InterruptSignal,
    session_debug_log::{DebugEventKind, SessionDebugLog},
    session_events::{ChildDisposition, ChildSummary, SessionEvent, TaskState},
    store::{SessionDatabase, SessionId, TimestampMs},
    tools::tasks::current_timestamp,
};

use super::{
    child_runner::{self, ChildAssembly},
    completion,
};

const DETACH_POLL: Duration = Duration::from_millis(25);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);
const ABORT_SETTLE: Duration = Duration::from_millis(100);

pub(super) struct LiveChild {
    pub summary: ChildSummary,
    pub interrupt: Arc<InterruptSignal>,
    pub detach: Arc<AtomicBool>,
    pub terminating: bool,
    pub completion: tokio::sync::watch::Sender<Option<ChildRunResult>>,
    pub abort: Option<AbortHandle>,
    pub generation: u64,
}

pub(super) struct Inner {
    pub runs: ChildRuns,
    pub admission: InputAdmission,
    pub events: Arc<dyn crate::session_events::EventSink>,
    pub assembly: ChildAssembly,
    pub debug_log: Arc<SessionDebugLog>,
    live: Mutex<HashMap<SessionId, LiveChild>>,
    next_generation: AtomicU64,
}

impl Inner {
    pub(super) fn live_snapshot(
        &self,
        child_id: &SessionId,
        generation: u64,
    ) -> Option<(ChildSummary, bool)> {
        self.live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(child_id)
            .filter(|entry| entry.generation == generation)
            .map(|entry| (entry.summary.clone(), entry.terminating))
    }

    pub(super) fn take_live(&self, child_id: &SessionId, generation: u64) -> Option<LiveChild> {
        let mut live = self
            .live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if live
            .get(child_id)
            .is_none_or(|entry| entry.generation != generation)
        {
            return None;
        }
        live.remove(child_id)
    }
}

pub struct ChildRegistry {
    inner: Arc<Inner>,
}

impl ChildRegistry {
    pub fn with_debug_log(
        parent_database: &SessionDatabase,
        assembly: ChildAssembly,
        debug_log: Arc<SessionDebugLog>,
    ) -> Self {
        let events = Arc::clone(&assembly.events);
        Self {
            inner: Arc::new(Inner {
                runs: ChildRuns::new(parent_database),
                admission: InputAdmission::new(parent_database),
                events,
                assembly,
                debug_log,
                live: Mutex::new(HashMap::new()),
                next_generation: AtomicU64::new(1),
            }),
        }
    }

    pub async fn terminate_all(&self, now: TimestampMs) {
        {
            let mut live = self
                .inner
                .live
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for entry in live.values_mut() {
                entry.terminating = true;
                entry.interrupt.request();
            }
        }
        let deadline = tokio::time::Instant::now() + SHUTDOWN_GRACE;
        loop {
            if !self.has_terminating_live() {
                break;
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            tokio::time::sleep(remaining.min(DETACH_POLL)).await;
        }
        let stragglers: Vec<(
            SessionId,
            ChildSummary,
            tokio::sync::watch::Sender<Option<ChildRunResult>>,
        )> = {
            let mut live = self
                .inner
                .live
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let ids: Vec<SessionId> = live
                .iter()
                .filter(|(_, entry)| entry.terminating)
                .map(|(child_id, _)| child_id.clone())
                .collect();
            for child_id in &ids {
                if let Some(entry) = live.get_mut(child_id)
                    && let Some(abort) = &entry.abort
                {
                    abort.abort();
                }
            }
            ids.into_iter()
                .filter_map(|child_id| {
                    live.remove(&child_id).map(|entry| {
                        let mut summary = entry.summary.clone();
                        summary.state = TaskState::Interrupted;
                        (child_id, summary, entry.completion)
                    })
                })
                .collect()
        };
        if !stragglers.is_empty() {
            tokio::time::sleep(ABORT_SETTLE).await;
        }
        let _ = self.inner.runs.reconcile_interrupted(now).await;
        for (_, summary, completion) in stragglers {
            self.inner.events.emit(SessionEvent::ChildCompleted {
                child: summary.clone(),
                notification: String::new(),
            });
            let _ = completion.send(Some(ChildRunResult {
                summary: summary.clone(),
                status: TaskState::Interrupted,
                report: String::new(),
                usage: None,
                output_file: None,
            }));
        }
    }

    fn has_terminating_live(&self) -> bool {
        self.inner
            .live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .any(|entry| entry.terminating)
    }

    pub async fn reconcile(&self, now: TimestampMs) -> Result<usize, crate::agents::AgentsError> {
        let count = self.inner.runs.reconcile_interrupted(now).await?;
        if count > 0 {
            self.inner.debug_log.record(
                now,
                DebugEventKind::ChildLifecycle {
                    child_id: format!("reconciled:{count}"),
                    agent: "all".to_owned(),
                    disposition: "background".to_owned(),
                    phase: "reconciled".to_owned(),
                    model: None,
                },
            );
        }
        Ok(count)
    }
}

impl Drop for ChildRegistry {
    fn drop(&mut self) {
        let mut live = self
            .inner
            .live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for entry in live.values_mut() {
            entry.terminating = true;
            entry.interrupt.request();
        }
    }
}

#[async_trait]
impl ChildSpawner for ChildRegistry {
    async fn spawn(
        &self,
        request: ChildSpawnRequest,
    ) -> Result<ChildSpawnOutcome, ChildSpawnError> {
        let inner = Arc::clone(&self.inner);
        let prepared = prepare(&inner, &request).await?;
        let background = request.background;
        let child_id = prepared.child_id.clone();
        let generation = prepared.generation;
        let summary = prepared.summary.clone();
        let detach = Arc::clone(&prepared.detach);
        let completion = prepared.completion.clone();
        let waiter_cancel = prepared.interrupt.token();
        let abort = spawn_run(inner.clone(), request, prepared);
        if let Some(entry) = inner
            .live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get_mut(&child_id)
            .filter(|entry| entry.generation == generation)
        {
            entry.abort = Some(abort);
        }
        if background {
            return Ok(ChildSpawnOutcome::Running {
                summary,
                completion: crate::agents::ChildCompletion::new(completion),
            });
        }
        let mut receiver = completion;
        let mut waiter_guard = Some(waiter_cancel.drop_guard());
        loop {
            if let Some(result) = receiver.borrow_and_update().clone() {
                if let Some(guard) = waiter_guard.take() {
                    guard.disarm();
                }
                return Ok(ChildSpawnOutcome::Completed(result));
            }
            if detach.load(Ordering::Relaxed) {
                if let Some(guard) = waiter_guard.take() {
                    guard.disarm();
                }
                let mut detached = summary.clone();
                detached.disposition = ChildDisposition::Background;
                return Ok(ChildSpawnOutcome::Running {
                    summary: detached,
                    completion: crate::agents::ChildCompletion::new(receiver),
                });
            }
            tokio::select! {
                changed = receiver.changed() => {
                    if changed.is_err() {
                        if let Some(result) = receiver.borrow().clone() {
                            if let Some(guard) = waiter_guard.take() {
                                guard.disarm();
                            }
                            return Ok(ChildSpawnOutcome::Completed(result));
                        }
                        return Err(ChildSpawnError::Failed {
                            reason: t!(crate::session::strings::CHILD_COMPLETION_LOST).to_string(),
                        });
                    }
                }
                () = tokio::time::sleep(DETACH_POLL) => {}
            }
        }
    }

    fn detach_foreground(&self) -> bool {
        let mut live = self
            .inner
            .live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for entry in live.values_mut() {
            if entry.summary.disposition == ChildDisposition::Foreground {
                entry.detach.store(true, Ordering::Relaxed);
                entry.summary.disposition = ChildDisposition::Background;
                self.inner.events.emit(SessionEvent::ChildUpdated {
                    child: entry.summary.clone(),
                });
                self.inner.debug_log.record(
                    current_timestamp(),
                    DebugEventKind::ChildLifecycle {
                        child_id: entry.summary.child_id.as_str().to_owned(),
                        agent: entry.summary.agent.clone(),
                        disposition: entry.summary.disposition.as_str().to_owned(),
                        phase: "detached".to_owned(),
                        model: (!entry.summary.model.is_empty())
                            .then(|| entry.summary.model.clone()),
                    },
                );
                return true;
            }
        }
        false
    }

    fn interrupt_child(&self, child_id: &SessionId) -> bool {
        let mut live = self
            .inner
            .live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match live.get_mut(child_id) {
            Some(entry) => {
                entry.terminating = true;
                entry.interrupt.request();
                true
            }
            None => false,
        }
    }

    async fn active(&self) -> Vec<ChildSummary> {
        self.inner
            .runs
            .active()
            .await
            .map(|records| records.iter().map(ChildRunRecord::summary).collect())
            .unwrap_or_default()
    }

    async fn child_record(&self, child_id: &SessionId) -> Option<ChildRunRecord> {
        self.inner.runs.child(child_id).await.ok().flatten()
    }
}

struct PreparedChild {
    child_id: SessionId,
    summary: ChildSummary,
    interrupt: Arc<InterruptSignal>,
    detach: Arc<AtomicBool>,
    completion: tokio::sync::watch::Receiver<Option<ChildRunResult>>,
    generation: u64,
}

fn spawn_run(
    inner: Arc<Inner>,
    request: ChildSpawnRequest,
    prepared: PreparedChild,
) -> AbortHandle {
    let finish_request = request.clone();
    let finish_child_id = prepared.child_id.clone();
    let generation = prepared.generation;
    let finish_inner = Arc::clone(&inner);
    let task = async move {
        let child_id = prepared.child_id;
        let mut summary = prepared.summary;
        let interrupt = prepared.interrupt;
        let now = current_timestamp();
        let output = if interrupt.is_requested() {
            child_runner::ChildRunOutput {
                state: TaskState::Interrupted,
                report: String::new(),
                usage: None,
                database: None,
            }
        } else {
            let _ = inner
                .runs
                .set_state(&child_id, TaskState::Running, Some(now), None)
                .await;
            summary.state = TaskState::Running;
            if let Some(entry) = inner
                .live
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get_mut(&child_id)
                .filter(|entry| entry.generation == generation)
            {
                entry.summary.state = TaskState::Running;
            }
            inner.events.emit(SessionEvent::ChildUpdated {
                child: summary.clone(),
            });
            inner.debug_log.record(
                now,
                DebugEventKind::ChildLifecycle {
                    child_id: child_id.as_str().to_owned(),
                    agent: summary.agent.clone(),
                    disposition: summary.disposition.as_str().to_owned(),
                    phase: "running".to_owned(),
                    model: (!summary.model.is_empty()).then(|| summary.model.clone()),
                },
            );
            let run = child_runner::run(
                &inner.assembly,
                &request,
                &child_id,
                Arc::clone(&interrupt),
                now,
            );
            tokio::pin!(run);
            let cancel = interrupt.token();
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    match tokio::time::timeout(SHUTDOWN_GRACE, &mut run).await {
                        Ok(output) => output,
                        Err(_) => child_runner::ChildRunOutput {
                            state: TaskState::Interrupted,
                            report: String::new(),
                            usage: None,
                            database: None,
                        },
                    }
                }
                output = &mut run => output,
            }
        };
        completion::finish(&inner, &request, &child_id, output, now, generation).await
    };
    let supervised = async move {
        match AssertUnwindSafe(task).catch_unwind().await {
            Ok(result) => result,
            Err(_) => {
                completion::finish(
                    &finish_inner,
                    &finish_request,
                    &finish_child_id,
                    child_runner::ChildRunOutput {
                        state: TaskState::Failed,
                        report: t!(crate::session::strings::CHILD_TASK_PANICKED).to_string(),
                        usage: None,
                        database: None,
                    },
                    current_timestamp(),
                    generation,
                )
                .await
            }
        }
    };
    let handle = tokio::spawn(supervised);
    handle.abort_handle()
}

async fn prepare(
    inner: &Inner,
    request: &ChildSpawnRequest,
) -> Result<PreparedChild, ChildSpawnError> {
    if crate::agents::builtin(&request.agent).is_none() {
        return Err(ChildSpawnError::Failed {
            reason: t!(
                crate::session::strings::UNKNOWN_AGENT,
                agent = request.agent.as_str()
            )
            .to_string(),
        });
    }
    let disposition = if request.background {
        ChildDisposition::Background
    } else {
        ChildDisposition::Foreground
    };
    let model = request.model.as_str().to_owned();
    let mut continuation = false;
    let child_id = match &request.child_id {
        Some(id) => {
            let record = inner
                .runs
                .child(id)
                .await
                .map_err(|error| ChildSpawnError::Failed {
                    reason: error.to_string(),
                })?
                .ok_or_else(|| ChildSpawnError::NotAChild {
                    child_id: id.clone(),
                })?;
            if record.backend != BUILTIN_BACKEND || record.agent != request.agent {
                match &request.new_child_id {
                    Some(child_id) => child_id.clone(),
                    None => new_child_id()?,
                }
            } else if record.state.is_active() {
                return Err(ChildSpawnError::Running {
                    child_id: id.clone(),
                });
            } else {
                inner
                    .runs
                    .restart(id, &request.label, disposition, &model)
                    .await
                    .map_err(|error| ChildSpawnError::Failed {
                        reason: error.to_string(),
                    })?;
                continuation = true;
                id.clone()
            }
        }
        None => match &request.new_child_id {
            Some(child_id) => child_id.clone(),
            None => new_child_id()?,
        },
    };
    if !continuation {
        inner
            .runs
            .record(&ChildRunRecord {
                child_id: child_id.clone(),
                backend: BUILTIN_BACKEND.to_owned(),
                agent: request.agent.clone(),
                label: request.label.clone(),
                disposition,
                state: TaskState::Queued,
                model: model.clone(),
                native_session_id: None,
                created_at: request.now,
                started_at: None,
                ended_at: None,
            })
            .await
            .map_err(|error| ChildSpawnError::Failed {
                reason: error.to_string(),
            })?;
    }
    let interrupt = Arc::new(InterruptSignal::child_of(&request.cancel));
    let detach = Arc::new(AtomicBool::new(false));
    let (completion_sender, completion_receiver) = tokio::sync::watch::channel(None);
    let summary = ChildSummary {
        child_id: child_id.clone(),
        agent: request.agent.clone(),
        label: request.label.clone(),
        disposition,
        state: TaskState::Queued,
        model,
    };
    let generation = inner.next_generation.fetch_add(1, Ordering::Relaxed);
    inner
        .live
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(
            child_id.clone(),
            LiveChild {
                summary: summary.clone(),
                interrupt: Arc::clone(&interrupt),
                detach: Arc::clone(&detach),
                terminating: false,
                completion: completion_sender,
                abort: None,
                generation,
            },
        );
    inner.events.emit(SessionEvent::ChildStarted {
        child: summary.clone(),
    });
    inner.debug_log.record(
        request.now,
        DebugEventKind::ChildLifecycle {
            child_id: child_id.as_str().to_owned(),
            agent: summary.agent.clone(),
            disposition: summary.disposition.as_str().to_owned(),
            phase: "queued".to_owned(),
            model: (!summary.model.is_empty()).then(|| summary.model.clone()),
        },
    );
    Ok(PreparedChild {
        child_id,
        summary,
        interrupt,
        detach,
        completion: completion_receiver,
        generation,
    })
}

fn new_child_id() -> Result<SessionId, ChildSpawnError> {
    SessionId::new(format!("c-{}", uuid::Uuid::new_v4().simple())).map_err(|error| {
        ChildSpawnError::Failed {
            reason: error.to_string(),
        }
    })
}
