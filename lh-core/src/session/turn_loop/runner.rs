use std::{
    num::NonZeroU16,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

use tokio::sync::mpsc::UnboundedSender;

use crate::{
    agents::ChildSpawner,
    compaction::MaskPlan,
    diagnostics::{ErrorRecord, Operation, record_named_operation},
    dynamic_workflows::{
        DynamicWorkflowRunDetails, DynamicWorkflowRunOverview, DynamicWorkflowStore,
    },
    entry_tree::{EntryOrdinal, MessageEntry, UserMessage},
    input_admission::DurableInput,
    project_state::{ProjectStatePaths, project_state_paths},
    provider::{ModelStreamEvent, Provider},
    request_construction::{ContextReport, ContextUsage},
    session::{SessionMetadata, UsageTotals, usage_totals},
    session_events::{DynamicWorkflowRunId, ToolImage, ToolRole},
    session_plan::PlanEntry,
    store::TimestampMs,
    tools::{SessionGrants, ToolResult, results::tool_images},
};

use super::{
    compaction_pass::{self, CompactionOutcome},
    compaction_plan::Trigger,
    completed_turn::CompletedTurn,
    delegation,
    engine::SessionEngine,
    error::TurnLoopError,
    goal::{self, PauseReason},
    hooks,
    interrupt::Interrupt,
    recovery::reconcile_lost_results,
    request_assembly,
    runner_reconcile::{TurnActiveGuard, TurnGuard},
    side_request::{self, SideAnswer},
    submit::{SubmitHandle, admit_input, admit_input_if_active},
    turn_step,
};

pub struct SessionRunner {
    pub(super) engine: SessionEngine,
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
        message: impl Into<UserMessage>,
        now: TimestampMs,
    ) -> Result<DurableInput, TurnLoopError> {
        admit_input(&self.engine.input_admission, message, now).await
    }

    pub async fn submit_if_active(
        &self,
        message: impl Into<UserMessage>,
        now: TimestampMs,
    ) -> Result<Option<DurableInput>, TurnLoopError> {
        admit_input_if_active(&self.engine.input_admission, message, now).await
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
        self.engine.context_cache.forget_entries();
        self.engine.context_cache.forget_system_prefix();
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
            .map_err(TurnLoopError::SessionPlan)?;
        self.engine.context_cache.forget_system_prefix();
        Ok(())
    }

    pub fn model(&self) -> String {
        self.engine
            .model
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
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

    pub fn set_approval_mode_override(&self, mode: crate::tools::ApprovalMode) {
        self.engine.approval.set_mode_override(mode);
    }

    pub fn tool_role(&self, tool_name: &str) -> ToolRole {
        self.engine.tools.role(tool_name)
    }

    pub fn project_state(&self) -> ProjectStatePaths {
        project_state_paths(&self.engine.workspace_root)
    }

    pub async fn tool_images(&self, result: &ToolResult) -> Vec<ToolImage> {
        tool_images(
            result,
            &self.engine.output_files,
            &self.project_state(),
            &self.engine.workspace_root,
        )
        .await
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
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        model.clone_into(&mut current);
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
            let earlier_goal = goal::current(&self.engine).await;
            hooks::turn_start(&self.engine, turn_index).await;
            let mut turn_guard = TurnGuard::new(&self.engine, turn_index);
            let started = Instant::now();
            let turn = match Box::pin(turn_step::run_turn(&self.engine, claimed, now)).await {
                Ok(turn) => turn,
                Err(error) => {
                    turn_guard.finish(hooks::TurnEndStatus::Failed).await;
                    goal::pause_with_notice(&self.engine, PauseReason::TurnFailed, now()).await;
                    record_turn(&self.engine, started.elapsed(), Some(&error));
                    return Err(error);
                }
            };
            record_turn(&self.engine, started.elapsed(), None);
            match turn {
                Some(turn) => {
                    let status = if self.engine.interrupt_signal.is_requested() {
                        hooks::TurnEndStatus::Interrupted
                    } else {
                        hooks::TurnEndStatus::Completed
                    };
                    turn_guard.finish(status).await;
                    turn_index += 1;
                    Box::pin(goal::after_turn(
                        &self.engine,
                        &turn,
                        earlier_goal.as_ref(),
                        now,
                    ))
                    .await?;
                    completed.push(turn);
                    if self.engine.interrupt_signal.is_requested() {
                        Box::pin(hooks::interrupted(&self.engine)).await;
                        return Err(TurnLoopError::Interrupted);
                    }
                }
                None => {
                    turn_guard.finish(hooks::TurnEndStatus::Interrupted).await;
                    Box::pin(hooks::interrupted(&self.engine)).await;
                    return Err(TurnLoopError::Interrupted);
                }
            }
        }
    }

    pub async fn end_session(&self) {
        Box::pin(hooks::session_end(&self.engine)).await;
    }

    #[cfg(feature = "sandbox")]
    pub async fn sandbox_range(&self) -> crate::sandbox::AccessRange {
        self.engine.sandbox.access_range().await
    }

    #[cfg(feature = "sandbox")]
    pub fn sandbox_cached_range(&self) -> Option<crate::sandbox::AccessRange> {
        self.engine.sandbox.cached_range()
    }

    pub async fn background_tasks(
        &self,
    ) -> Result<Vec<crate::session_events::TaskSummary>, TurnLoopError> {
        self.engine
            .tasks
            .active()
            .await
            .map_err(TurnLoopError::BackgroundTask)
    }

    pub async fn task_output(
        &self,
        task_id: &crate::session_events::TaskId,
        cursor: u64,
    ) -> Result<crate::tools::tasks::TaskQuery, TurnLoopError> {
        self.engine
            .tasks
            .query(task_id, cursor)
            .await
            .map_err(TurnLoopError::BackgroundTask)
    }

    pub async fn stop_background_command(&self, task_id: &crate::session_events::TaskId) {
        self.engine.tasks.stop_for_user(task_id).await;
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

    pub async fn usage_totals(&self) -> Result<UsageTotals, TurnLoopError> {
        let rows = self
            .engine
            .usage
            .all()
            .await
            .map_err(TurnLoopError::Session)?;
        Ok(usage_totals(&rows))
    }

    pub async fn context_usage(&self) -> Result<ContextUsage, TurnLoopError> {
        compaction_pass::context_usage(&self.engine).await
    }

    pub async fn masked_outputs(&self) -> Result<MaskPlan, TurnLoopError> {
        request_assembly::masked_outputs(&self.engine).await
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
        Box::pin(delegation::request_subtask(&self.engine, request, now)).await
    }

    pub fn leave_subtask_to_running_turn(
        &self,
        request: super::subtask::SubtaskRequest,
    ) -> Option<super::subtask::SubtaskRequest> {
        delegation::leave_to_running_turn(&self.engine, request)
    }

    pub fn next_waiting_subtask(&self) -> Option<super::subtask::SubtaskRequest> {
        super::subtask::next_waiting(&self.engine)
    }

    pub async fn run_dynamic_workflow(
        &self,
        request: super::delegation::DynamicWorkflowRequest,
        now: TimestampMs,
    ) -> Result<crate::dynamic_workflows::DynamicWorkflowOutcome, TurnLoopError> {
        Box::pin(delegation::run_dynamic_workflow(&self.engine, request, now)).await
    }

    pub fn stop_dynamic_workflow(&self, run_id: &DynamicWorkflowRunId) -> bool {
        self.engine.active_dynamic_workflows.stop_run(run_id)
    }

    pub fn stop_dynamic_workflow_agent(
        &self,
        run_id: &DynamicWorkflowRunId,
        start_order: i64,
    ) -> bool {
        self.engine
            .active_dynamic_workflows
            .stop_agent(run_id, start_order)
    }

    pub async fn dynamic_workflow_runs(
        &self,
    ) -> Result<Vec<DynamicWorkflowRunOverview>, TurnLoopError> {
        DynamicWorkflowStore::new(&self.engine.database)
            .run_overviews()
            .await
            .map_err(TurnLoopError::DynamicWorkflows)
    }

    pub async fn dynamic_workflow_run(
        &self,
        run_id: &DynamicWorkflowRunId,
    ) -> Result<Option<DynamicWorkflowRunDetails>, TurnLoopError> {
        DynamicWorkflowStore::new(&self.engine.database)
            .run_details(run_id)
            .await
            .map_err(TurnLoopError::DynamicWorkflows)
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
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(instructions);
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
        compaction_pass::run_pass(&self.engine, leaf, Trigger::Manual(instructions), None, now)
            .await
    }
}

fn record_turn(engine: &SessionEngine, duration: Duration, error: Option<&TurnLoopError>) {
    record_named_operation(
        Operation::Turn,
        None,
        Some(&engine.session_id),
        duration,
        error.is_some(),
    );
    if let Some(error) = error.filter(|error| {
        !matches!(
            error,
            TurnLoopError::Provider(_) | TurnLoopError::Interrupted
        )
    }) {
        ErrorRecord::new("session", "turn", &error.to_string())
            .in_session(&engine.session_id)
            .send();
    }
}
