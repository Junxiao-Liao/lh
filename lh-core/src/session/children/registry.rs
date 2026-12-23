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
use tokio_util::sync::CancellationToken;

use crate::{
    agents::{
        BUILTIN_BACKEND, ChildCancelScope, ChildInspection, ChildRunRecord, ChildRunResult,
        ChildRuns, ChildSpawnError, ChildSpawnOutcome, ChildSpawnRequest, ChildSpawner,
    },
    input_admission::InputAdmission,
    session::turn_loop::InterruptSignal,
    session_debug_log::{DebugEventKind, SessionDebugLog},
    session_events::{ChildDisposition, ChildSummary, SessionEvent, TaskState},
    store::{SessionDatabase, SessionId, TimestampMs},
    tools::tasks::current_timestamp,
};

use super::{
    child_runner::{self, ChildAssembly, ChildExecutionSlots},
    completion,
};

const DETACH_POLL: Duration = Duration::from_millis(25);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);
const CLEANUP_GRACE: Duration = Duration::from_secs(2);
const ABORT_SETTLE: Duration = Duration::from_millis(100);

pub(super) struct LiveChild {
    pub summary: ChildSummary,
    pub interrupt: Arc<InterruptSignal>,
    pub detach: Arc<AtomicBool>,
    pub cancel_scope: ChildCancelScope,
    pub terminating: bool,
    pub completion: tokio::sync::watch::Sender<Option<ChildRunResult>>,
    pub completion_rx: tokio::sync::watch::Receiver<Option<ChildRunResult>>,
    pub slots: ChildExecutionSlots,
    pub abort: Option<AbortHandle>,
    pub generation: u64,
}

pub(super) struct Inner {
    pub runs: ChildRuns,
    pub admission: InputAdmission,
    pub events: Arc<dyn crate::session_events::EventSink>,
    pub assembly: ChildAssembly,
    pub debug_log: Arc<SessionDebugLog>,
    session_cancel: CancellationToken,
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

    fn live_database(&self, child_id: &SessionId) -> Option<SessionDatabase> {
        self.live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(child_id)
            .and_then(|entry| entry.slots.cached_database())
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
                session_cancel: CancellationToken::new(),
                live: Mutex::new(HashMap::new()),
                next_generation: AtomicU64::new(1),
            }),
        }
    }

    pub fn has_live_children(&self) -> bool {
        !self
            .inner
            .live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_empty()
    }

    pub async fn terminate_foreground(&self, now: TimestampMs) {
        let targets: Vec<(SessionId, u64)> = {
            let mut live = self
                .inner
                .live
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut selected = Vec::new();
            for (child_id, entry) in live.iter_mut() {
                if entry.cancel_scope == ChildCancelScope::CallerTurn
                    && entry.summary.disposition == ChildDisposition::Foreground
                {
                    entry.terminating = true;
                    entry.interrupt.request();
                    selected.push((child_id.clone(), entry.generation));
                }
            }
            selected
        };
        if targets.is_empty() {
            return;
        }
        let deadline = tokio::time::Instant::now() + SHUTDOWN_GRACE;
        loop {
            if !self.has_terminating_targets(&targets) {
                break;
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            tokio::time::sleep(remaining.min(DETACH_POLL)).await;
        }
        let stragglers = self.drain_stragglers(&targets);
        if !stragglers.is_empty() {
            tokio::time::sleep(ABORT_SETTLE).await;
            self.finalize_stragglers(stragglers, now).await;
        }
    }

    pub async fn terminate_all(&self, now: TimestampMs) {
        self.inner.session_cancel.cancel();
        let targets: Vec<(SessionId, u64)> = {
            let mut live = self
                .inner
                .live
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut selected = Vec::new();
            for (child_id, entry) in live.iter_mut() {
                entry.terminating = true;
                entry.interrupt.request();
                selected.push((child_id.clone(), entry.generation));
            }
            selected
        };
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
        let stragglers = self.drain_stragglers(&targets);
        if !stragglers.is_empty() {
            tokio::time::sleep(ABORT_SETTLE).await;
            self.finalize_stragglers(stragglers, now).await;
        }
        let reason = t!(crate::session::strings::CHILD_CANCELLED).to_string();
        let _ = self.inner.runs.reconcile_interrupted(now, &reason).await;
    }

    fn has_terminating_targets(&self, targets: &[(SessionId, u64)]) -> bool {
        let live = self
            .inner
            .live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        targets.iter().any(|(child_id, generation)| {
            live.get(child_id)
                .is_some_and(|entry| entry.generation == *generation && entry.terminating)
        })
    }

    fn has_terminating_live(&self) -> bool {
        self.inner
            .live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .values()
            .any(|entry| entry.terminating)
    }

    fn drain_stragglers(&self, targets: &[(SessionId, u64)]) -> Vec<LiveChild> {
        let mut live = self
            .inner
            .live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut stragglers = Vec::new();
        for (child_id, generation) in targets {
            let matches = live
                .get(child_id)
                .is_some_and(|entry| entry.generation == *generation && entry.terminating);
            if !matches {
                continue;
            }
            if let Some(entry) = live.remove(child_id) {
                if let Some(abort) = &entry.abort {
                    abort.abort();
                }
                stragglers.push(entry);
            }
        }
        stragglers
    }

    async fn finalize_stragglers(&self, stragglers: Vec<LiveChild>, now: TimestampMs) {
        let reason = t!(crate::session::strings::CHILD_CANCELLED).to_string();
        for entry in stragglers {
            if !entry.slots.ended.swap(true, Ordering::AcqRel)
                && let Some(runner) = entry.slots.runner.get()
            {
                let _ = tokio::time::timeout(CLEANUP_GRACE, runner.end_session()).await;
            }
            let resumable = entry.slots.cached_database().is_some();
            let mut summary = entry.summary.clone();
            summary.state = TaskState::Interrupted;
            summary.failure_reason = Some(reason.clone());
            summary.resumable = resumable;
            let _ = self
                .inner
                .runs
                .set_end(
                    &summary.child_id,
                    TaskState::Interrupted,
                    summary.disposition,
                    now,
                    Some(reason.as_str()),
                    resumable,
                )
                .await;
            self.inner.events.emit(SessionEvent::ChildCompleted {
                child: summary.clone(),
                notification: String::new(),
            });
            let _ = entry.completion.send(Some(ChildRunResult {
                summary,
                status: TaskState::Interrupted,
                report: String::new(),
                usage: None,
                output_file: None,
            }));
        }
    }

    pub async fn visible_children(&self) -> Vec<ChildSummary> {
        let Ok(records) = self.inner.runs.all().await else {
            return Vec::new();
        };
        records
            .into_iter()
            .filter(|record| {
                record.state.is_active()
                    || (record.resumable
                        && matches!(record.state, TaskState::Interrupted | TaskState::Failed))
            })
            .map(|record| record.summary())
            .collect()
    }

    pub async fn reconcile(
        &self,
        now: TimestampMs,
    ) -> Result<Vec<ChildRunRecord>, crate::agents::AgentsError> {
        let reason = t!(crate::session::strings::CHILD_INTERRUPTED_ON_REOPEN).to_string();
        let reconciled = self.inner.runs.reconcile_interrupted(now, &reason).await?;
        for record in &reconciled {
            if record.backend == BUILTIN_BACKEND {
                let notice = t!(
                    crate::session::strings::CHILD_INTERRUPTED_RECONCILE_NOTIFICATION,
                    agent = record.agent.as_str(),
                    label = record.label.as_str(),
                    child_id = record.child_id.as_str()
                )
                .to_string();
                if let Ok(payload) = serde_json::to_string(&notice) {
                    let _ = self.inner.admission.admit(&payload, now).await;
                }
            }
            self.inner.events.emit(SessionEvent::ChildUpdated {
                child: record.summary(),
            });
        }
        if !reconciled.is_empty() {
            self.inner.debug_log.record(
                now,
                DebugEventKind::ChildLifecycle {
                    child_id: format!("reconciled:{}", reconciled.len()),
                    agent: "all".to_owned(),
                    disposition: "background".to_owned(),
                    phase: "reconciled".to_owned(),
                    model: None,
                },
            );
        }
        Ok(reconciled)
    }
}

impl Drop for ChildRegistry {
    fn drop(&mut self) {
        self.inner.session_cancel.cancel();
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
            if detach.load(Ordering::Acquire) {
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
                entry.detach.store(true, Ordering::Release);
                entry.summary.disposition = ChildDisposition::Background;
                entry.cancel_scope = ChildCancelScope::SessionLifetime;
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

    async fn cancel_child(
        &self,
        child_id: &SessionId,
        now: TimestampMs,
    ) -> Result<ChildRunRecord, ChildSpawnError> {
        let live_target = {
            let mut live = self
                .inner
                .live
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            live.get_mut(child_id).map(|entry| {
                entry.terminating = true;
                entry.interrupt.request();
                (entry.generation, entry.completion_rx.clone())
            })
        };
        if let Some((generation, mut receiver)) = live_target {
            let wait_result =
                tokio::time::timeout(SHUTDOWN_GRACE + CLEANUP_GRACE, async move {
                    loop {
                        if receiver.borrow_and_update().is_some() {
                            return;
                        }
                        if receiver.changed().await.is_err() {
                            return;
                        }
                    }
                })
                .await;
            if wait_result.is_err() {
                let stragglers = self.drain_stragglers(&[(child_id.clone(), generation)]);
                if !stragglers.is_empty() {
                    tokio::time::sleep(ABORT_SETTLE).await;
                    self.finalize_stragglers(stragglers, now).await;
                }
            }
        }
        let record = self
            .inner
            .runs
            .child(child_id)
            .await
            .map_err(|error| ChildSpawnError::Failed {
                reason: error.to_string(),
            })?
            .ok_or_else(|| ChildSpawnError::NotAChild {
                child_id: child_id.clone(),
            })?;
        if record.state.is_active() {
            let reason = t!(crate::session::strings::CHILD_CANCELLED).to_string();
            let resumable = record.backend == BUILTIN_BACKEND;
            self.inner
                .runs
                .set_end(
                    child_id,
                    TaskState::Interrupted,
                    record.disposition,
                    now,
                    Some(reason.as_str()),
                    resumable,
                )
                .await
                .map_err(|error| ChildSpawnError::Failed {
                    reason: error.to_string(),
                })?;
            let mut updated = record;
            updated.state = TaskState::Interrupted;
            updated.failure_reason = Some(reason);
            updated.resumable = resumable;
            updated.ended_at = Some(now);
            self.inner.events.emit(SessionEvent::ChildCompleted {
                child: updated.summary(),
                notification: String::new(),
            });
            return Ok(updated);
        }
        Ok(record)
    }

    async fn inspect_child(
        &self,
        child_id: &SessionId,
    ) -> Result<ChildInspection, ChildSpawnError> {
        let record = self
            .inner
            .runs
            .child(child_id)
            .await
            .map_err(|error| ChildSpawnError::Failed {
                reason: error.to_string(),
            })?
            .ok_or_else(|| ChildSpawnError::NotAChild {
                child_id: child_id.clone(),
            })?;
        let database = match self.inner.live_database(child_id) {
            Some(db) => Some(db),
            None => (self.inner.assembly.openers.open_read_only)(child_id.clone())
                .await
                .ok()
                .flatten(),
        };
        let inspected = match &database {
            Some(db) => Some(child_runner::inspect_database(db).await),
            None => None,
        };
        Ok(ChildInspection {
            child_id: record.child_id,
            agent: record.agent,
            label: record.label,
            disposition: record.disposition,
            state: record.state,
            model: record.model,
            attempt: record.attempt,
            resumable: record.resumable,
            failure_reason: record.failure_reason,
            created_at_ms: record.created_at.0,
            started_at_ms: record.started_at.map(|ts| ts.0),
            ended_at_ms: record.ended_at.map(|ts| ts.0),
            last_assistant_summary: inspected
                .as_ref()
                .and_then(|info| info.last_assistant_summary.clone()),
            recent_tool_calls: inspected
                .as_ref()
                .map(|info| info.recent_tool_calls.clone())
                .unwrap_or_default(),
            output_spool_path: inspected
                .as_ref()
                .and_then(|info| info.output_spool_path.clone()),
        })
    }

    async fn active(&self) -> Vec<ChildSummary> {
        self.inner
            .runs
            .active()
            .await
            .map(|records| records.iter().map(ChildRunRecord::summary).collect())
            .unwrap_or_default()
    }

    async fn all_children(&self) -> Vec<ChildRunRecord> {
        self.inner.runs.all().await.unwrap_or_default()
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
    slots: ChildExecutionSlots,
    completion: tokio::sync::watch::Receiver<Option<ChildRunResult>>,
    generation: u64,
}

enum RunWait {
    Finished(child_runner::ChildRunOutput),
    Cancelled,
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
        let detach = prepared.detach;
        let slots = prepared.slots;
        let now = current_timestamp();
        let caller_cancelled =
            request.cancel_scope == ChildCancelScope::CallerTurn && request.cancel.is_cancelled();
        let output = if interrupt.is_requested() || caller_cancelled {
            interrupt.request();
            child_runner::ChildRunOutput {
                state: TaskState::Interrupted,
                report: String::new(),
                failure_reason: Some(t!(crate::session::strings::CHILD_CANCELLED).to_string()),
                resumable: request.resuming,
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
                slots.clone(),
                now,
            );
            tokio::pin!(run);
            let interrupt_cancel = interrupt.token();
            let caller_cancel = request.cancel.clone();
            let mut watch_caller = request.cancel_scope == ChildCancelScope::CallerTurn;
            let wait = loop {
                tokio::select! {
                    biased;
                    _ = interrupt_cancel.cancelled() => {
                        break RunWait::Cancelled;
                    }
                    _ = caller_cancel.cancelled(), if watch_caller => {
                        if detach.load(Ordering::Acquire) {
                            watch_caller = false;
                        } else {
                            interrupt.request();
                            break RunWait::Cancelled;
                        }
                    }
                    output = &mut run => {
                        break RunWait::Finished(output);
                    }
                }
            };
            match wait {
                RunWait::Finished(output) => output,
                RunWait::Cancelled => {
                    match tokio::time::timeout(SHUTDOWN_GRACE, &mut run).await {
                        Ok(output) => output,
                        Err(_) => {
                            if !slots.ended.swap(true, Ordering::AcqRel)
                                && let Some(runner) = slots.runner.get()
                            {
                                let _ =
                                    tokio::time::timeout(CLEANUP_GRACE, runner.end_session()).await;
                            }
                            let database = slots.cached_database();
                            let resumable = database.is_some() || request.resuming;
                            child_runner::ChildRunOutput {
                                state: TaskState::Interrupted,
                                report: String::new(),
                                failure_reason: Some(
                                    t!(crate::session::strings::CHILD_CANCELLED).to_string(),
                                ),
                                resumable,
                                usage: None,
                                database,
                            }
                        }
                    }
                }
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
                        failure_reason: Some(
                            t!(crate::session::strings::CHILD_TASK_PANICKED).to_string(),
                        ),
                        resumable: finish_request.resuming
                            || finish_inner.live_database(&finish_child_id).is_some(),
                        usage: None,
                        database: finish_inner.live_database(&finish_child_id),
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
    let mut attempt = 1u32;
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
            if record.backend != BUILTIN_BACKEND {
                return Err(ChildSpawnError::LegacyBackend {
                    child_id: id.clone(),
                });
            }
            if record.agent != request.agent {
                return Err(ChildSpawnError::AgentMismatch {
                    child_id: id.clone(),
                    requested: request.agent.clone(),
                    actual: record.agent,
                });
            }
            if record.state.is_active() {
                return Err(ChildSpawnError::Running {
                    child_id: id.clone(),
                });
            }
            if !record.resumable
                && !matches!(
                    record.state,
                    TaskState::Completed | TaskState::Failed | TaskState::Interrupted
                )
            {
                return Err(ChildSpawnError::NotResumable {
                    child_id: id.clone(),
                    state: record.state,
                });
            }
            attempt = inner
                .runs
                .restart(id, &request.label, disposition, &model)
                .await
                .map_err(|error| ChildSpawnError::Failed {
                    reason: error.to_string(),
                })?;
            continuation = true;
            id.clone()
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
                attempt: 1,
                failure_reason: None,
                resumable: false,
                created_at: request.now,
                started_at: None,
                ended_at: None,
            })
            .await
            .map_err(|error| ChildSpawnError::Failed {
                reason: error.to_string(),
            })?;
    }
    let interrupt = Arc::new(InterruptSignal::child_of(&inner.session_cancel));
    let detach = Arc::new(AtomicBool::new(false));
    let slots = ChildExecutionSlots::new();
    let (completion_sender, completion_receiver) = tokio::sync::watch::channel(None);
    let summary = ChildSummary {
        child_id: child_id.clone(),
        agent: request.agent.clone(),
        label: request.label.clone(),
        disposition,
        state: TaskState::Queued,
        model,
        attempt,
        failure_reason: None,
        resumable: continuation,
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
                cancel_scope: request.cancel_scope,
                terminating: false,
                completion: completion_sender,
                completion_rx: completion_receiver.clone(),
                slots: slots.clone(),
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
        slots,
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
