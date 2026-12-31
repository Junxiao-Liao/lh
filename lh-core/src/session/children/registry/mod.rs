mod lifecycle;
mod spawn;

use rust_i18n::t;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use tokio::task::AbortHandle;
use tokio_util::sync::CancellationToken;

use crate::{
    agents::{
        BUILTIN_BACKEND, ChildCancelScope, ChildInspection, ChildRunRecord, ChildRunResult,
        ChildRuns, ChildSpawnError, ChildSpawnOutcome, ChildSpawnRequest, ChildSpawner,
        interrupted_by_session_close_notice,
    },
    input_admission::InputAdmission,
    provider::Usage,
    session::turn_loop::InterruptSignal,
    session_debug_log::{DebugEventKind, SessionDebugLog},
    session_events::{ChildDisposition, ChildSummary, SessionEvent, TaskState},
    store::{SessionDatabase, SessionId, TimestampMs},
};

use self::spawn::{prepare, spawn_run};

use super::child_runner::{ChildAssembly, ChildExecutionSlots, recorded_usage};

pub(super) const DETACH_POLL: Duration = Duration::from_millis(25);
pub(super) const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);
pub(super) const CLEANUP_GRACE: Duration = Duration::from_secs(2);
pub(super) const ABORT_SETTLE: Duration = Duration::from_millis(100);

pub(in crate::session::children) struct LiveChild {
    pub summary: ChildSummary,
    pub interrupt: Arc<InterruptSignal>,
    pub detach: Arc<AtomicBool>,
    pub cancel_scope: ChildCancelScope,
    pub notify_parent: bool,
    pub terminating: bool,
    pub completion: tokio::sync::watch::Sender<Option<ChildRunResult>>,
    pub completion_rx: tokio::sync::watch::Receiver<Option<ChildRunResult>>,
    pub slots: ChildExecutionSlots,
    pub abort: Option<AbortHandle>,
    pub generation: u64,
}

pub(in crate::session::children) struct Inner {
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
    pub(in crate::session::children) fn live_snapshot(
        &self,
        child_id: &SessionId,
        generation: u64,
    ) -> Option<(ChildSummary, bool)> {
        self.live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(child_id)
            .filter(|entry| entry.generation == generation)
            .map(|entry| (entry.summary.clone(), entry.terminating))
    }

    pub(in crate::session::children) fn take_live(
        &self,
        child_id: &SessionId,
        generation: u64,
    ) -> Option<LiveChild> {
        let mut live = self
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if live
            .get(child_id)
            .is_none_or(|entry| entry.generation != generation)
        {
            return None;
        }
        live.remove(child_id)
    }

    pub(in crate::session::children) async fn admit_notice(&self, text: &str, now: TimestampMs) {
        if let Ok(payload) = serde_json::to_string(text) {
            let _ = self.admission.admit(&payload, now).await;
        }
    }

    pub(in crate::session::children) async fn report_interruption_by_session_close(
        &self,
        child: &ChildSummary,
        notify_parent: bool,
        now: TimestampMs,
    ) {
        if notify_parent
            && self.session_cancel.is_cancelled()
            && child.state == TaskState::Interrupted
            && child.disposition == ChildDisposition::Background
        {
            self.admit_notice(&interrupted_by_session_close_notice(child), now)
                .await;
        }
    }

    fn notifies_parent(&self, child_id: &SessionId) -> bool {
        self.live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(child_id)
            .is_some_and(|entry| entry.notify_parent)
    }

    fn live_database(&self, child_id: &SessionId) -> Option<SessionDatabase> {
        self.live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(child_id)
            .and_then(|entry| entry.slots.cached_database())
    }
}

pub(crate) struct ChildRegistry {
    pub(super) inner: Arc<Inner>,
}

impl ChildRegistry {
    pub(crate) fn with_debug_log(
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

    pub(crate) async fn visible_children(&self) -> Vec<ChildSummary> {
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

    pub(crate) async fn reconcile(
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
                self.inner.admit_notice(&notice, now).await;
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
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
        let abort = spawn_run(Arc::clone(&inner), request, prepared);
        if let Some(entry) = inner
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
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
            let current = receiver.borrow_and_update().clone();
            if let Some(result) = current {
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
                        let last = receiver.borrow().clone();
                        if let Some(result) = last {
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
        self.detach_foreground_impl()
    }
    fn interrupt_child(&self, child_id: &SessionId) -> bool {
        self.interrupt_child_impl(child_id)
    }
    async fn cancel_child(
        &self,
        child_id: &SessionId,
        now: TimestampMs,
    ) -> Result<ChildRunRecord, ChildSpawnError> {
        self.cancel_child_impl(child_id, now).await
    }
    async fn inspect_child(
        &self,
        child_id: &SessionId,
    ) -> Result<ChildInspection, ChildSpawnError> {
        self.inspect_child_impl(child_id).await
    }
    async fn active(&self) -> Vec<ChildSummary> {
        self.active_impl().await
    }
    async fn all_children(&self) -> Vec<ChildRunRecord> {
        self.all_children_impl().await
    }
    async fn recorded_usage(&self, child_id: &SessionId) -> Option<Usage> {
        let database = self.child_database(child_id).await?;
        recorded_usage(&database).await
    }
    async fn child_record(&self, child_id: &SessionId) -> Option<ChildRunRecord> {
        self.child_record_impl(child_id).await
    }
}
