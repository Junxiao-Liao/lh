use std::{
    num::NonZeroU16,
    sync::{Arc, atomic::Ordering},
};

use crate::{agents::ChildSpawner, entry_tree::EntryOrdinal, store::TimestampMs};

use super::{
    engine::SessionEngine, error::TurnLoopError, hooks, recovery::reconcile_lost_results,
    runner::SessionRunner,
};

impl SessionRunner {
    pub async fn children(&self) -> Vec<crate::session_events::ChildSummary> {
        match &self.engine.children {
            Some(children) => {
                let workflow_agents =
                    crate::dynamic_workflows::DynamicWorkflowStore::new(&self.engine.database)
                        .agent_session_ids()
                        .await
                        .unwrap_or_default();
                let mut children = children.visible_children().await;
                children.retain(|child| !workflow_agents.contains(child.child_id.as_str()));
                children
            }
            None => Vec::new(),
        }
    }

    pub async fn resume_child(
        &self,
        child_id: &crate::store::SessionId,
        task: Option<String>,
        background: bool,
        now: TimestampMs,
    ) -> Result<crate::session_events::ChildSummary, TurnLoopError> {
        let children = self.child_registry()?;
        let record = children.child_record(child_id).await.ok_or_else(|| {
            invalid_child_state(&crate::agents::ChildSpawnError::NotAChild {
                child_id: child_id.clone(),
            })
        })?;
        let prompt = match task {
            Some(text) if !text.trim().is_empty() => text,
            _ if matches!(
                record.state,
                crate::session_events::TaskState::Failed
                    | crate::session_events::TaskState::Interrupted
            ) =>
            {
                let reason = record
                    .failure_reason
                    .as_deref()
                    .unwrap_or_else(|| record.state.as_str());
                crate::prompts::render_template(
                    crate::prompts::prompt_text(include_str!(
                        "../../../prompts/agents/resume_recovery.md"
                    )),
                    &[("reason", reason)],
                )
            }
            _ => {
                return Err(TurnLoopError::EmptyInput);
            }
        };
        let model = crate::provider::ModelReference::parse(&record.model).ok_or_else(|| {
            TurnLoopError::Agents(crate::agents::AgentsError::InvalidState {
                value: rust_i18n::t!(
                    crate::session::strings::INVALID_MODEL_REFERENCE,
                    model = record.model.as_str()
                )
                .to_string(),
            })
        })?;
        let call_entry = self
            .engine
            .entry_tree
            .active_leaf()
            .await
            .map_err(TurnLoopError::EntryTree)?
            .unwrap_or(EntryOrdinal(0));
        let (cancel_scope, cancel) = if background {
            (
                crate::agents::ChildCancelScope::SessionLifetime,
                tokio_util::sync::CancellationToken::new(),
            )
        } else {
            (
                crate::agents::ChildCancelScope::CallerTurn,
                self.engine.interrupt_signal.token(),
            )
        };
        match children
            .spawn(crate::agents::ChildSpawnRequest {
                agent: record.agent,
                task: prompt,
                label: record.label,
                model,
                effort: None,
                background,
                notify_parent: true,
                cancel_scope,
                resuming: true,
                child_id: Some(child_id.clone()),
                new_child_id: None,
                cancel,
                response_usages: None,
                call_entry,
                now,
            })
            .await
            .map_err(|error| invalid_child_state(&error))?
        {
            crate::agents::ChildSpawnOutcome::Completed(result) => Ok(result.summary),
            crate::agents::ChildSpawnOutcome::Running { summary, .. } => Ok(summary),
        }
    }

    pub async fn cancel_child(
        &self,
        child_id: &crate::store::SessionId,
        now: TimestampMs,
    ) -> Result<crate::session_events::ChildSummary, TurnLoopError> {
        self.child_registry()?
            .cancel_child_for_user(child_id, now)
            .await
            .map_err(|error| invalid_child_state(&error))
    }

    fn child_registry(&self) -> Result<&crate::session::children::ChildRegistry, TurnLoopError> {
        self.engine.children.as_deref().ok_or_else(|| {
            invalid_child_state(&rust_i18n::t!(
                crate::session::strings::DELEGATION_UNAVAILABLE
            ))
        })
    }

    pub(crate) async fn reconcile_children(&self, now: TimestampMs) -> Result<(), TurnLoopError> {
        if let Some(children) = &self.engine.children {
            children
                .reconcile(now)
                .await
                .map_err(TurnLoopError::Agents)?;
        }
        Ok(())
    }

    pub(crate) async fn reconcile_lost_results(
        &self,
        now: TimestampMs,
    ) -> Result<(), TurnLoopError> {
        let mut clock = || now;
        reconcile_lost_results(&self.engine.entry_tree, &mut clock).await
    }

    pub(crate) async fn reconcile_dynamic_workflows(&self) -> Result<(), TurnLoopError> {
        crate::dynamic_workflows::DynamicWorkflowStore::new(&self.engine.database)
            .reconcile_interrupted()
            .await
            .map_err(TurnLoopError::DynamicWorkflows)?;
        Ok(())
    }

    pub async fn has_pending_input(&self) -> bool {
        self.engine
            .input_admission
            .pending_inputs_after(None, NonZeroU16::MIN)
            .await
            .is_ok_and(|inputs| !inputs.is_empty())
    }

    pub(crate) async fn reconcile_background_tasks(
        &self,
        now: TimestampMs,
    ) -> Result<(), TurnLoopError> {
        self.engine
            .tasks
            .reconcile_interrupted(now)
            .await
            .map_err(TurnLoopError::BackgroundTask)?;
        Ok(())
    }
}

pub(super) struct TurnActiveGuard(pub(super) Arc<std::sync::atomic::AtomicBool>);

impl Drop for TurnActiveGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

pub(super) struct TurnGuard<'a> {
    engine: &'a SessionEngine,
    turn_index: usize,
    finished: bool,
}

impl<'a> TurnGuard<'a> {
    pub(super) fn new(engine: &'a SessionEngine, turn_index: usize) -> Self {
        Self {
            engine,
            turn_index,
            finished: false,
        }
    }

    pub(super) async fn finish(&mut self, status: hooks::TurnEndStatus) {
        if self.finished {
            return;
        }
        self.finished = true;
        hooks::turn_end(self.engine, self.turn_index, status).await;
    }
}

impl Drop for TurnGuard<'_> {
    fn drop(&mut self) {
        if !self.finished && self.engine.child_prompt.is_none() {
            self.engine.sandbox.end_turn_best_effort();
        }
    }
}

fn invalid_child_state(reason: &dyn std::fmt::Display) -> TurnLoopError {
    TurnLoopError::Agents(crate::agents::AgentsError::InvalidState {
        value: reason.to_string(),
    })
}
