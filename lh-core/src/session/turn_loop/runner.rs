use std::{
    num::NonZeroU16,
    sync::{Arc, atomic::Ordering},
};

use tokio::sync::mpsc::UnboundedSender;

use crate::{
    agents::ChildSpawner,
    entry_tree::{EntryOrdinal, MessageEntry},
    input_admission::DurableInput,
    provider::{ModelStreamEvent, Provider},
    request_construction::ContextReport,
    session::{SessionMetadata, UsageTotals, usage_totals},
    session_debug_log::DebugEventKind,
    session_plan::PlanEntry,
    store::TimestampMs,
    tools::SessionGrants,
};

use super::{
    compaction_pass::{self, CompactionOutcome, Trigger},
    completed_turn::CompletedTurn,
    delegation,
    engine::SessionEngine,
    error::TurnLoopError,
    hooks,
    interrupt::Interrupt,
    recovery::reconcile_lost_results,
    request_assembly,
    side_request::{self, SideAnswer},
    submit::{SubmitHandle, admit_input, admit_input_if_active},
    turn_step,
};

pub struct SessionRunner {
    engine: SessionEngine,
}

impl SessionRunner {
    pub(crate) fn new(engine: SessionEngine) -> Self {
        Self { engine }
    }

    pub fn with_extra_system_sections(mut self, sections: Vec<String>) -> Self {
        self.engine.extra_system_sections = sections;
        self
    }

    pub fn interrupt(&self) -> Interrupt {
        Interrupt::from_signal(&self.engine.interrupt_signal)
    }

    pub async fn submit(
        &self,
        text: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, TurnLoopError> {
        admit_input(&self.engine.input_admission, text, now).await
    }

    pub async fn submit_if_active(
        &self,
        text: &str,
        now: TimestampMs,
    ) -> Result<Option<DurableInput>, TurnLoopError> {
        admit_input_if_active(&self.engine.input_admission, text, now).await
    }

    pub fn submit_handle(&self) -> SubmitHandle {
        SubmitHandle::open(
            self.engine.input_admission.clone(),
            Arc::clone(&self.engine.ownership),
        )
    }

    pub async fn metadata(&self) -> Result<SessionMetadata, TurnLoopError> {
        self.engine
            .session
            .metadata()
            .await
            .map_err(TurnLoopError::Session)
    }

    pub async fn history_page(
        &self,
        after: Option<EntryOrdinal>,
        limit: NonZeroU16,
    ) -> Result<Vec<MessageEntry>, TurnLoopError> {
        self.engine
            .entry_tree
            .entries_after(after, limit)
            .await
            .map_err(TurnLoopError::EntryTree)
    }

    pub async fn active_leaf(&self) -> Result<Option<EntryOrdinal>, TurnLoopError> {
        self.engine
            .entry_tree
            .active_leaf()
            .await
            .map_err(TurnLoopError::EntryTree)
    }

    pub async fn set_active_leaf(
        &self,
        leaf: Option<EntryOrdinal>,
        now: TimestampMs,
    ) -> Result<(), TurnLoopError> {
        self.engine.context_cache.invalidate_branch();
        self.engine
            .entry_tree
            .set_active_leaf(leaf, now)
            .await
            .map_err(TurnLoopError::EntryTree)
    }

    pub fn session_grants(&self) -> SessionGrants {
        SessionGrants::new(&self.engine.database)
    }

    pub async fn plan(&self) -> Result<Vec<PlanEntry>, TurnLoopError> {
        self.engine
            .plan
            .entries()
            .await
            .map_err(TurnLoopError::SessionPlan)
    }

    pub async fn set_plan(
        &self,
        entries: Vec<PlanEntry>,
        now: TimestampMs,
    ) -> Result<(), TurnLoopError> {
        self.engine
            .plan_writer
            .replace_plan(entries, now)
            .await
            .map_err(TurnLoopError::SessionPlan)
    }

    pub fn model(&self) -> String {
        self.engine
            .model
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn thinking(&self) -> f64 {
        self.engine.thinking_value()
    }

    pub fn set_thinking(&self, thinking: f64) {
        self.engine.set_thinking_value(thinking);
    }

    pub fn approval_mode(&self) -> crate::tools::ApprovalMode {
        self.engine.approval.mode()
    }

    pub fn set_approval_mode_override(
        &self,
        mode: crate::tools::ApprovalMode,
        now: TimestampMs,
    ) {
        self.engine
            .approval
            .set_mode_override(mode, "acp_session", now);
    }

    pub async fn active_branch_entries(&self) -> Result<Vec<MessageEntry>, TurnLoopError> {
        let Some(leaf) = self.active_leaf().await? else {
            return Ok(Vec::new());
        };
        self.engine
            .entry_tree
            .branch_entries(leaf, None)
            .await
            .map_err(TurnLoopError::EntryTree)
    }

    pub async fn terminate_background(&self, now: TimestampMs) {
        self.engine.tasks.shutdown(now).await;
        if let Some(children) = &self.engine.children {
            children.terminate_all(now).await;
        }
    }

    pub fn set_provider(&self, provider: Arc<dyn Provider>) {
        self.engine.provider.replace(provider);
    }

    pub async fn set_model(&self, model: &str, now: TimestampMs) -> Result<(), TurnLoopError> {
        self.engine
            .session
            .set_model(model, now)
            .await
            .map_err(TurnLoopError::Session)?;
        let mut current = self
            .engine
            .model
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *current = model.to_owned();
        Ok(())
    }

    pub async fn run_turns(
        &self,
        now: &mut (dyn FnMut() -> TimestampMs + Send),
    ) -> Result<Vec<CompletedTurn>, TurnLoopError> {
        let _input_activity = self.engine.input_admission.activate();
        self.engine.turn_active.store(true, Ordering::Relaxed);
        let _active = TurnActiveGuard(Arc::clone(&self.engine.turn_active));
        reconcile_lost_results(&self.engine.entry_tree, now).await?;
        self.engine.context_cache.invalidate_branch();
        turn_step::rebuild_memory(&self.engine).await;
        hooks::session_start(&self.engine).await;
        let mut completed = Vec::new();
        let mut turn_index = 0usize;
        loop {
            let claimed = self
                .engine
                .input_admission
                .claim_pending_inputs_draining(now())
                .await
                .map_err(TurnLoopError::InputAdmission)?;
            if claimed.is_empty() {
                return Ok(completed);
            }
            hooks::turn_start(&self.engine, turn_index).await;
            let mut turn_guard = TurnGuard::new(&self.engine, turn_index);
            self.engine.approval.observe_mode("turn_start", now());
            let turn = match turn_step::run_turn(&self.engine, claimed, now).await {
                Ok(turn) => turn,
                Err(error) => {
                    turn_guard.finish(hooks::TurnEndStatus::Failed).await;
                    self.engine.debug_log.record(
                        now(),
                        DebugEventKind::Error {
                            operation: "run_turn".to_owned(),
                            context: Some(format!("turn_index={turn_index}")),
                            message: error.to_string(),
                        },
                    );
                    return Err(error);
                }
            };
            match turn {
                Some(turn) => {
                    let status = if self.engine.interrupt_signal.is_requested() {
                        hooks::TurnEndStatus::Interrupted
                    } else {
                        hooks::TurnEndStatus::Completed
                    };
                    turn_guard.finish(status).await;
                    turn_index += 1;
                    completed.push(turn);
                    if self.engine.interrupt_signal.is_requested() {
                        hooks::interrupted(&self.engine).await;
                        return Err(TurnLoopError::Interrupted);
                    }
                }
                None => {
                    turn_guard.finish(hooks::TurnEndStatus::Interrupted).await;
                    hooks::interrupted(&self.engine).await;
                    return Err(TurnLoopError::Interrupted);
                }
            }
        }
    }

    pub async fn end_session(&self) {
        hooks::session_end(&self.engine).await;
    }

    #[cfg(feature = "sandbox")]
    pub async fn sandbox_range(&self) -> crate::sandbox::AccessRange {
        self.engine.sandbox.access_range().await
    }

    #[cfg(feature = "sandbox")]
    pub fn sandbox_cached_range(&self) -> Option<crate::sandbox::AccessRange> {
        self.engine.sandbox.cached_range()
    }

    pub async fn background_tasks(&self) -> Result<Vec<crate::TaskSummary>, TurnLoopError> {
        self.engine
            .tasks
            .active()
            .await
            .map_err(TurnLoopError::BackgroundTask)
    }

    pub async fn task_output(
        &self,
        task_id: &crate::TaskId,
        cursor: u64,
    ) -> Result<crate::TaskQuery, TurnLoopError> {
        self.engine
            .tasks
            .query(task_id, cursor)
            .await
            .map_err(TurnLoopError::BackgroundTask)
    }

    pub fn background_foreground_command(&self) -> bool {
        self.engine.tasks.background_foreground_command()
    }

    pub fn background_foreground_subtask(&self) -> bool {
        self.engine
            .children
            .as_ref()
            .is_some_and(|children| children.detach_foreground())
    }

    pub fn observe_mode(&self, now: TimestampMs) {
        self.engine.approval.observe_mode("configuration", now);
    }

    pub async fn children(&self) -> Vec<crate::session_events::ChildSummary> {
        match &self.engine.children {
            Some(children) => children.visible_children().await,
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
        let Some(children) = &self.engine.children else {
            return Err(TurnLoopError::Agents(crate::agents::AgentsError::InvalidState {
                value: rust_i18n::t!(crate::session::strings::DELEGATION_UNAVAILABLE).to_string(),
            }));
        };
        let record = children
            .child_record(child_id)
            .await
            .ok_or_else(|| {
                TurnLoopError::Agents(crate::agents::AgentsError::InvalidState {
                    value: crate::agents::ChildSpawnError::NotAChild {
                        child_id: child_id.clone(),
                    }
                    .to_string(),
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
                call_entry,
                now,
            })
            .await
            .map_err(|error| {
                TurnLoopError::Agents(crate::agents::AgentsError::InvalidState {
                    value: error.to_string(),
                })
            })? {
            crate::agents::ChildSpawnOutcome::Completed(result) => Ok(result.summary),
            crate::agents::ChildSpawnOutcome::Running { summary, .. } => Ok(summary),
        }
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

    pub(crate) async fn reconcile_dynamic_workflows(
        &self,
        now: TimestampMs,
    ) -> Result<(), TurnLoopError> {
        crate::dynamic_workflows::DynamicWorkflowStore::new(&self.engine.database)
            .reconcile_interrupted(now)
            .await
            .map_err(TurnLoopError::DynamicWorkflows)?;
        Ok(())
    }

    pub async fn has_pending_input(&self) -> bool {
        self.engine
            .input_admission
            .pending_inputs_after(None, NonZeroU16::MIN)
            .await
            .map(|inputs| !inputs.is_empty())
            .unwrap_or(false)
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

    pub async fn usage_totals(&self) -> Result<UsageTotals, TurnLoopError> {
        let rows = self
            .engine
            .usage
            .all()
            .await
            .map_err(TurnLoopError::Session)?;
        Ok(usage_totals(&rows))
    }

    pub async fn context_report(&self) -> Result<ContextReport, TurnLoopError> {
        request_assembly::build_context_report(&self.engine).await
    }

    pub async fn side_request(
        &self,
        question: &str,
        events: UnboundedSender<ModelStreamEvent>,
        cancel: tokio_util::sync::CancellationToken,
        now: &mut (dyn FnMut() -> TimestampMs + Send),
    ) -> Result<SideAnswer, TurnLoopError> {
        side_request::run(&self.engine, question, events, cancel, now).await
    }

    pub async fn request_subtask(
        &self,
        request: super::subtask::SubtaskRequest,
        now: TimestampMs,
    ) -> Result<super::subtask::SubtaskOutcome, TurnLoopError> {
        delegation::request_subtask(&self.engine, request, now).await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn run_dynamic_workflow(
        &self,
        name: &str,
        origin: crate::dynamic_workflows::DynamicWorkflowOrigin,
        script: &str,
        arguments: serde_json::Value,
        budget_tokens: Option<u64>,
        resume: Option<crate::session_events::DynamicWorkflowRunId>,
        now: TimestampMs,
    ) -> Result<crate::dynamic_workflows::DynamicWorkflowOutcome, TurnLoopError> {
        delegation::run_dynamic_workflow(
            &self.engine,
            name,
            origin,
            script,
            arguments,
            budget_tokens,
            resume,
            now,
        )
        .await
    }

    pub async fn run_deep_research(
        &self,
        launch: crate::deep_research::DeepResearchLaunch,
        now: TimestampMs,
    ) -> Result<crate::deep_research::DeepResearchOutcome, TurnLoopError> {
        delegation::run_deep_research(&self.engine, launch, now).await
    }

    pub async fn list_deep_research_runs(&self) -> Vec<crate::deep_research::DeepResearchListing> {
        delegation::list_deep_research_runs(&self.engine).await
    }

    pub async fn read_deep_research_passage(
        &self,
        run_id: &crate::session_events::DeepResearchRunId,
        passage_id: &crate::deep_research::PassageId,
    ) -> Result<crate::deep_research::RetainedPassage, TurnLoopError> {
        delegation::read_deep_research_passage(&self.engine, run_id, passage_id).await
    }

    pub async fn request_compaction(
        &self,
        instructions: Option<String>,
        now: &mut (dyn FnMut() -> TimestampMs + Send),
    ) -> Result<CompactionOutcome, TurnLoopError> {
        if self.engine.turn_active.load(Ordering::Relaxed) {
            *self
                .engine
                .pending_compaction
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(instructions);
            return Ok(CompactionOutcome::Pending);
        }
        let Some(leaf) = self
            .engine
            .entry_tree
            .active_leaf()
            .await
            .map_err(TurnLoopError::EntryTree)?
        else {
            return Ok(CompactionOutcome::NothingToCompact);
        };
        let start = self
            .engine
            .live_contexts
            .open_live_context()
            .await
            .map_err(TurnLoopError::LiveContext)?
            .map(|open| open.start_entry)
            .unwrap_or(EntryOrdinal(0));
        compaction_pass::run_pass(
            &self.engine,
            leaf,
            start,
            Trigger::Manual(instructions),
            now,
        )
        .await
    }
}

struct TurnActiveGuard(Arc<std::sync::atomic::AtomicBool>);

impl Drop for TurnActiveGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

struct TurnGuard<'a> {
    engine: &'a SessionEngine,
    turn_index: usize,
    finished: bool,
}

impl<'a> TurnGuard<'a> {
    fn new(engine: &'a SessionEngine, turn_index: usize) -> Self {
        Self {
            engine,
            turn_index,
            finished: false,
        }
    }

    async fn finish(&mut self, status: hooks::TurnEndStatus) {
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
