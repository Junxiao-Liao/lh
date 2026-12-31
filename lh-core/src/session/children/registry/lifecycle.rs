use rust_i18n::t;
use std::sync::atomic::Ordering;

use crate::{
    agents::{
        BUILTIN_BACKEND, ChildCancelScope, ChildEndUpdate, ChildInspection, ChildRunRecord,
        ChildRunResult, ChildSpawnError, cancelled_by_user_notice,
    },
    project_state::project_state_paths,
    session::children::child_runner,
    session_debug_log::DebugEventKind,
    session_events::{ChildDisposition, ChildSummary, SessionEvent, TaskState},
    store::{SessionDatabase, SessionId, TimestampMs},
    tools::tasks::current_timestamp,
};

use super::{ABORT_SETTLE, CLEANUP_GRACE, ChildRegistry, DETACH_POLL, LiveChild, SHUTDOWN_GRACE};

impl ChildRegistry {
    pub(crate) async fn terminate_foreground(&self, now: TimestampMs) {
        let targets: Vec<(SessionId, u64)> = {
            let mut live = self
                .inner
                .live
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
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

    pub(crate) async fn terminate_all(&self, now: TimestampMs) {
        self.inner.session_cancel.cancel();
        let targets: Vec<(SessionId, u64)> = {
            let mut live = self
                .inner
                .live
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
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
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        targets.iter().any(|(child_id, generation)| {
            live.get(child_id)
                .is_some_and(|entry| entry.generation == *generation && entry.terminating)
        })
    }

    fn has_terminating_live(&self) -> bool {
        self.inner
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .any(|entry| entry.terminating)
    }

    fn drain_stragglers(&self, targets: &[(SessionId, u64)]) -> Vec<LiveChild> {
        let mut live = self
            .inner
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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
                let _ = tokio::time::timeout(CLEANUP_GRACE, Box::pin(runner.end_session())).await;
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
                    ChildEndUpdate {
                        state: TaskState::Interrupted,
                        disposition: summary.disposition,
                        ended_at: now,
                        failure_reason: Some(reason.as_str()),
                        resumable,
                    },
                )
                .await;
            self.inner
                .report_interruption_by_session_close(&summary, entry.notify_parent, now)
                .await;
            self.inner.events.emit(SessionEvent::ChildCompleted {
                child: summary.clone(),
                notification: String::new(),
            });
            let _ = entry.completion.send(Some(ChildRunResult {
                summary,
                status: TaskState::Interrupted,
                report: String::new(),
                full_report: String::new(),
                usage: None,
                output_file: None,
            }));
        }
    }

    pub(super) fn detach_foreground_impl(&self) -> bool {
        let mut live = self
            .inner
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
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

    pub(super) fn interrupt_child_impl(&self, child_id: &SessionId) -> bool {
        let mut live = self
            .inner
            .live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match live.get_mut(child_id) {
            Some(entry) => {
                entry.terminating = true;
                entry.interrupt.request();
                true
            }
            None => false,
        }
    }

    pub(crate) async fn cancel_child_for_user(
        &self,
        child_id: &SessionId,
        now: TimestampMs,
    ) -> Result<ChildSummary, ChildSpawnError> {
        let notifies_parent = self.inner.notifies_parent(child_id);
        let child = self.cancel_child_impl(child_id, now).await?.summary();
        if notifies_parent
            && child.state == TaskState::Interrupted
            && child.disposition == ChildDisposition::Background
        {
            self.inner
                .admit_notice(&cancelled_by_user_notice(&child), now)
                .await;
        }
        Ok(child)
    }

    pub(super) async fn cancel_child_impl(
        &self,
        child_id: &SessionId,
        now: TimestampMs,
    ) -> Result<ChildRunRecord, ChildSpawnError> {
        let live_target = {
            let mut live = self
                .inner
                .live
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            live.get_mut(child_id).map(|entry| {
                entry.terminating = true;
                entry.interrupt.request();
                (entry.generation, entry.completion_rx.clone())
            })
        };
        if let Some((generation, mut receiver)) = live_target {
            let wait_result = tokio::time::timeout(SHUTDOWN_GRACE + CLEANUP_GRACE, async move {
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
                    ChildEndUpdate {
                        state: TaskState::Interrupted,
                        disposition: record.disposition,
                        ended_at: now,
                        failure_reason: Some(reason.as_str()),
                        resumable,
                    },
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

    pub(super) async fn child_database(&self, child_id: &SessionId) -> Option<SessionDatabase> {
        match self.inner.live_database(child_id) {
            Some(database) => Some(database),
            None => (self.inner.assembly.openers.open_read_only)(child_id.clone())
                .await
                .ok()
                .flatten(),
        }
    }

    pub(super) async fn inspect_child_impl(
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
        let database = self.child_database(child_id).await;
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
            recent_tool_calls: inspected
                .as_ref()
                .map_or_default(|info| info.recent_tool_calls.clone()),
            output_spool_path: inspected
                .as_ref()
                .and_then(|info| info.output_spool_path.as_deref())
                .map(|recorded| {
                    project_state_paths(&self.inner.assembly.workspace_root)
                        .resolve_recorded_path(recorded)
                        .to_string_lossy()
                        .into_owned()
                }),
            last_output: inspected.and_then(|info| info.last_output),
        })
    }

    pub(super) async fn active_impl(&self) -> Vec<ChildSummary> {
        self.inner
            .runs
            .active()
            .await
            .map_or_default(|records| records.iter().map(ChildRunRecord::summary).collect())
    }

    pub(super) async fn all_children_impl(&self) -> Vec<ChildRunRecord> {
        self.inner.runs.all().await.unwrap_or_default()
    }

    pub(super) async fn child_record_impl(&self, child_id: &SessionId) -> Option<ChildRunRecord> {
        self.inner.runs.child(child_id).await.ok().flatten()
    }
}
