use crate::tools::ExecutionLocation;

use std::{
    num::NonZeroU16,
    sync::{Arc, atomic::Ordering},
};

use tokio::sync::mpsc::UnboundedSender;

use crate::{
    agents::{ChildSpawner, parent_catalog},
    compaction::{MaskPlan, estimate_entries, plan_mask},
    entry_tree::{EntryKind, EntryOrdinal, EntryTree, EntryTreeError, MessageEntry, text_payload},
    input_admission::{ClaimedInput, DurableInput},
    provider::{ModelRequest, ModelResponse, ModelStreamEvent, ProviderErrorKind},
    request_construction::{
        ContextReport, PrefixSections, UsageBaseline, assemble_context_report, build,
        render_catalog_section, render_memory_section, render_plan_section, render_skills_section,
    },
    skills,
    session::{SessionMetadata, UsageTotals, ensure_title, usage_totals},
    session_debug_log::{CacheOutcome, DebugEventKind},
    session_events::{RequestKind, SessionEvent, ToolOutcome, ToolProgress},
    session_plan::PlanEntry,
    store::TimestampMs,
    tools::{
        EffectOutcome, ExecutionOutcome, SessionGrants, Termination, ToolCallContext, ToolResult,
        tool_call_payload, tool_result_payload,
    },
};

use super::{
    completed_turn::CompletedTurn,
    compaction_pass::{self, CompactionOutcome, Trigger},
    context::ContextReason,
    engine::SessionEngine,
    error::TurnLoopError,
    interrupt::Interrupt,
    recovery::reconcile_lost_results,
    side_request::{self, SideAnswer},
    submit::{SubmitHandle, admit_input},
};

/// The turn-loop orchestrator. It borrows the assembled [`SessionEngine`] and
/// drives turns over it; assembly lives in the composition root, not here.
pub struct SessionRunner {
    engine: SessionEngine,
}

impl SessionRunner {
    pub(crate) fn new(engine: SessionEngine) -> Self {
        Self { engine }
    }

    pub fn interrupt(&self) -> Interrupt {
        Interrupt::from_state(&self.engine.interrupt_state)
    }

    pub async fn submit(
        &self,
        text: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, TurnLoopError> {
        admit_input(&self.engine.input_admission, text, now).await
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

    /// Moves the active leaf (conversation undo). Files and external effects
    /// are untouched; this rewinds the conversation only.
    pub async fn set_active_leaf(
        &self,
        leaf: Option<EntryOrdinal>,
        now: TimestampMs,
    ) -> Result<(), TurnLoopError> {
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

    /// The user's plan edit: applies immediately and steers the next request.
    /// It writes session state only, so it passes no approval gate.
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

    /// Persists the session model and applies it to the next request. The
    /// shared field lets a running session switch models without reassembly.
    pub fn model(&self) -> String {
        self.engine
            .model
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn approval_mode(&self) -> crate::tools::ApprovalMode {
        self.engine.approval.mode()
    }

    pub async fn active_branch_entries(&self) -> Result<Vec<MessageEntry>, TurnLoopError> {
        let Some(mut current) = self.active_leaf().await? else {
            return Ok(Vec::new());
        };
        let mut chain = Vec::new();
        loop {
            let entry = self
                .engine
                .entry_tree
                .entry(current)
                .await
                .map_err(TurnLoopError::EntryTree)?
                .ok_or(TurnLoopError::EntryTree(
                    EntryTreeError::InvalidTranscript { ordinal: current },
                ))?;
            let parent = entry.parent;
            chain.push(entry);
            match parent {
                Some(ordinal) => current = ordinal,
                None => {
                    chain.reverse();
                    return Ok(chain);
                }
            }
        }
    }

    pub async fn terminate_background(&self, now: TimestampMs) {
        self.engine.tasks.terminate_all(now).await;
        if let Some(children) = &self.engine.children {
            children.terminate_all(now).await;
        }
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
        self.engine.interrupt_state.store(false, Ordering::Relaxed);
        self.engine.turn_active.store(true, Ordering::Relaxed);
        let _active = TurnActiveGuard(Arc::clone(&self.engine.turn_active));
        reconcile_lost_results(&self.engine.entry_tree, now).await?;
        self.rebuild_memory().await;
        super::hooks::session_start(&self.engine).await;
        let mut completed = Vec::new();
        let mut turn_index = 0usize;
        loop {
            let claimed = self
                .engine
                .input_admission
                .claim_pending_inputs(now())
                .await
                .map_err(TurnLoopError::InputAdmission)?;
            if claimed.is_empty() {
                return Ok(completed);
            }
            super::hooks::turn_start(&self.engine, turn_index).await;
            self.engine.approval.observe_mode("turn_start", now());
            let turn = match self.run_turn(claimed, now).await {
                Ok(turn) => turn,
                Err(error) => {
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
                    super::hooks::turn_end(&self.engine, turn_index).await;
                    turn_index += 1;
                    completed.push(turn);
                    if self.engine.interrupt_state.load(Ordering::Relaxed) {
                        super::hooks::interrupted(&self.engine).await;
                        return Err(TurnLoopError::Interrupted);
                    }
                }
                None => {
                    super::hooks::interrupted(&self.engine).await;
                    return Err(TurnLoopError::Interrupted);
                }
            }
        }
    }

    /// Ends the session: fires `session_end` and releases every extension VM.
    /// The frontend calls this at session close; dropping the runner is the
    /// backstop that releases the VMs without the handler.
    pub async fn end_session(&self) {
        super::hooks::session_end(&self.engine).await;
    }

    /// The current desired access range, for `/config`. Bundled release only.
    #[cfg(feature = "sandbox")]
    pub async fn sandbox_range(&self) -> crate::sandbox::AccessRange {
        self.engine.sandbox.access_range().await
    }

    /// The last applied range, for the status line. `None` before first use.
    #[cfg(feature = "sandbox")]
    pub fn sandbox_cached_range(&self) -> Option<crate::sandbox::AccessRange> {
        self.engine.sandbox.cached_range()
    }

    /// Whether the project holds valid memory entries: the frontend's
    /// auto-mode study gate reads this before switching. A scan failure
    /// reads as unstudied, so the gate offers the pass rather than skipping it.
    pub async fn has_memory_entries(&self) -> bool {
        self.engine.memory.has_entries().await.unwrap_or(false)
    }

    /// The active background tasks for the footer, newest first.
    pub async fn background_tasks(&self) -> Result<Vec<crate::TaskSummary>, TurnLoopError> {
        self.engine
            .tasks
            .active()
            .await
            .map_err(TurnLoopError::BackgroundTask)
    }

    /// Read a background task's state and the output since a byte cursor.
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

    /// Ctrl+B: move the running foreground command of the active turn to the
    /// background. Returns whether a running command was detached.
    pub fn background_foreground_command(&self) -> bool {
        self.engine.tasks.background_foreground_command()
    }

    /// Ctrl+B: move the running foreground subtask to the background without
    /// restarting it. Returns whether a foreground child was detached.
    pub fn background_foreground_subtask(&self) -> bool {
        self.engine
            .children
            .as_ref()
            .is_some_and(|children| children.detach_foreground())
    }

    /// Checks whether configuration changed the permission mode and logs the
    /// transition into the session debug log.
    pub fn observe_mode(&self, now: TimestampMs) {
        self.engine.approval.observe_mode("configuration", now);
    }

    /// The active child runs for the footer, newest first.
    pub async fn children(&self) -> Vec<crate::session_events::ChildSummary> {
        match &self.engine.children {
            Some(children) => children.active().await,
            None => Vec::new(),
        }
    }

    /// A fresh owner reconciles child records left active by a dead process.
    pub(crate) async fn reconcile_children(&self, now: TimestampMs) -> Result<(), TurnLoopError> {
        if let Some(children) = &self.engine.children {
            children.reconcile(now).await.map_err(TurnLoopError::Agents)?;
        }
        Ok(())
    }

    /// A fresh owner reconciles workflow runs left active by a dead process;
    /// an interrupted run stays resumable through replay.
    pub(crate) async fn reconcile_workflows(&self, now: TimestampMs) -> Result<(), TurnLoopError> {
        crate::workflows::WorkflowStore::new(&self.engine.database)
            .reconcile_interrupted(now)
            .await
            .map_err(TurnLoopError::Workflows)?;
        Ok(())
    }

    /// Whether input or a task notification waits for a turn boundary. The
    /// frontend uses it to start a turn for an idle completion notification.
    pub async fn has_pending_input(&self) -> bool {
        self.engine
            .input_admission
            .pending_inputs_after(None, std::num::NonZeroU16::MIN)
            .await
            .map(|inputs| !inputs.is_empty())
            .unwrap_or(false)
    }

    /// A fresh owner reconciles task records left active by a dead process.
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

    /// Regenerates the memory index file at session start and completed
    /// interaction boundaries; a failure is visible but never kills the turn.
    async fn rebuild_memory(&self) {
        if let Err(error) = self.engine.memory.rebuild().await {
            let message = error.to_string();
            self.engine.debug_log.record(
                crate::tools::tasks::current_timestamp(),
                DebugEventKind::Error {
                    operation: "memory_rebuild".to_owned(),
                    context: None,
                    message: message.clone(),
                },
            );
            self.engine
                .events
                .emit(SessionEvent::MemoryRebuildFailed { message });
        }
    }

    async fn run_turn(
        &self,
        claimed: Vec<ClaimedInput>,
        now: &mut (dyn FnMut() -> TimestampMs + Send),
    ) -> Result<Option<CompletedTurn>, TurnLoopError> {
        self.engine.events.emit(SessionEvent::TurnStarted);
        let mut user_entries: Vec<MessageEntry> =
            claimed.iter().map(|input| input.entry.clone()).collect();
        let mut leaf = claimed[claimed.len() - 1].entry.ordinal;
        let start = self.context_start(leaf, now()).await?;
        let first_user_text = if self
            .engine
            .session
            .metadata()
            .await
            .map_err(TurnLoopError::Session)?
            .title
            .is_none()
        {
            self.engine
                .entry_tree
                .first_user_text()
                .await
                .map_err(TurnLoopError::EntryTree)?
        } else {
            None
        };
        ensure_title(&self.engine.session, first_user_text.as_deref(), now())
            .await
            .map_err(TurnLoopError::Session)?;
        loop {
            if self.engine.interrupt_state.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let plan = self
                .engine
                .plan
                .entries()
                .await
                .map_err(TurnLoopError::SessionPlan)?;
            let request = assemble_request(&self.engine, leaf, start, &plan).await?;
            let request_start = now();
            let (stream_tx, mut stream_rx) = tokio::sync::mpsc::unbounded_channel();
            let sink = Arc::clone(&self.engine.events);
            let relay = tokio::spawn(async move {
                while let Some(event) = stream_rx.recv().await {
                    match event {
                        ModelStreamEvent::TextDelta(delta) => {
                            sink.emit(SessionEvent::AssistantTextDelta { delta });
                        }
                        ModelStreamEvent::ThinkingDelta(delta) => {
                            sink.emit(SessionEvent::AssistantThinkingDelta { delta });
                        }
                        ModelStreamEvent::ToolCallDelta {
                            index,
                            call_id,
                            tool_name,
                            arguments_delta,
                        } => {
                            sink.emit(SessionEvent::ToolCallDelta {
                                index,
                                call_id,
                                tool_name,
                                arguments_delta,
                            });
                        }
                        ModelStreamEvent::Usage(_) => {}
                    }
                }
            });
            let response = self
                .engine
                .provider
                .complete_stream(&request, stream_tx, Arc::clone(&self.engine.interrupt_state))
                .await;
            let _ = relay.await;
            let duration_ms = now().0.saturating_sub(request_start.0).max(0) as u64;
            let ModelResponse {
                text,
                tool_calls,
                usage,
                finish_reason: _,
                reasoning,
            } = match response {
                Ok(response) => {
                    let usage = response.usage;
                    self.engine.debug_log.record(
                        now(),
                        DebugEventKind::ProviderRequested {
                            purpose: "turn".to_owned(),
                            model: request.model.clone(),
                            duration_ms,
                            outcome: "completed".to_owned(),
                            uncached_input_tokens: usage.map(|u| u.uncached_input),
                            cache_read_tokens: usage.map(|u| u.cache_read),
                            cache_write_tokens: usage.map(|u| u.cache_write),
                            output_tokens: usage.map(|u| u.output),
                            reasoning_tokens: usage.and_then(|u| u.reasoning),
                            cache_outcome: CacheOutcome::from_counts(
                                usage.is_some(),
                                usage.map(|u| u.cache_read),
                            ),
                            error_kind: None,
                        },
                    );
                    response
                }
                Err(error) if error.kind == ProviderErrorKind::Cancelled => {
                    return Ok(None);
                }
                Err(error) => {
                    self.engine.debug_log.record(
                        now(),
                        DebugEventKind::ProviderRequested {
                            purpose: "turn".to_owned(),
                            model: request.model.clone(),
                            duration_ms,
                            outcome: "failed".to_owned(),
                            uncached_input_tokens: None,
                            cache_read_tokens: None,
                            cache_write_tokens: None,
                            output_tokens: None,
                            reasoning_tokens: None,
                            cache_outcome: CacheOutcome::Unavailable,
                            error_kind: Some(format!("{:?}", error.kind).to_lowercase()),
                        },
                    );
                    self.engine.debug_log.record(
                        now(),
                        DebugEventKind::Error {
                            operation: "provider_turn".to_owned(),
                            context: Some(request.model.clone()),
                            message: error.to_string(),
                        },
                    );
                    return Err(TurnLoopError::Provider(error));
                }
            };
            self.engine
                .usage
                .record(
                    RequestKind::Turn,
                    &request.model,
                    Some(leaf),
                    usage,
                    duration_ms,
                    now(),
                )
                .await
                .map_err(TurnLoopError::Session)?;
            if let Some(parent_usage) = &self.engine.parent_usage {
                parent_usage
                    .record(
                        RequestKind::Child,
                        &request.model,
                        None,
                        usage,
                        duration_ms,
                        now(),
                    )
                    .await
                    .map_err(TurnLoopError::Session)?;
            }
            self.engine.events.emit(SessionEvent::RequestCompleted {
                kind: RequestKind::Turn,
                usage,
                duration_ms,
            });
            if !reasoning.is_empty() {
                let reasoning_payload = serde_json::to_string(&reasoning)
                    .map_err(|source| TurnLoopError::PayloadEncode { source })?;
                let reasoning_entry = self
                    .engine
                    .entry_tree
                    .append(EntryKind::AssistantReasoning, &reasoning_payload, now())
                    .await
                    .map_err(TurnLoopError::EntryTree)?;
                leaf = reasoning_entry.ordinal;
            }
            if tool_calls.is_empty() {
                let text = text.unwrap_or_default();
                let assistant_entry = self
                    .engine
                    .entry_tree
                    .append(
                        EntryKind::AssistantMessage,
                        &text_payload(&text).map_err(TurnLoopError::EntryTree)?,
                        now(),
                    )
                    .await
                    .map_err(TurnLoopError::EntryTree)?;
                self.engine.events.emit(SessionEvent::AssistantMessage {
                    ordinal: assistant_entry.ordinal,
                    text: text.clone(),
                });
                let boundary_entry = self
                    .engine
                    .entry_tree
                    .append(EntryKind::TurnBoundary, "{}", now())
                    .await
                    .map_err(TurnLoopError::EntryTree)?;
                self.engine.events.emit(SessionEvent::TurnBoundary {
                    ordinal: boundary_entry.ordinal,
                });
                self.compact_at_boundary(boundary_entry.ordinal, start, now)
                    .await?;
                super::subtask::run_pending(&self.engine, now()).await?;
                self.rebuild_memory().await;
                return Ok(Some(CompletedTurn {
                    user_entries,
                    assistant_entry,
                    boundary_entry,
                }));
            }
            if let Some(text) = text.filter(|text| !text.is_empty()) {
                let assistant_entry = self
                    .engine
                    .entry_tree
                    .append(
                        EntryKind::AssistantMessage,
                        &text_payload(&text).map_err(TurnLoopError::EntryTree)?,
                        now(),
                    )
                    .await
                    .map_err(TurnLoopError::EntryTree)?;
                self.engine.events.emit(SessionEvent::AssistantMessage {
                    ordinal: assistant_entry.ordinal,
                    text: text.clone(),
                });
                leaf = assistant_entry.ordinal;
            }
            let mut interrupted = false;
            for call in tool_calls {
                if self.engine.interrupt_state.load(Ordering::Relaxed) {
                    interrupted = true;
                    break;
                }
                let entry = self
                    .engine
                    .entry_tree
                    .append(
                        EntryKind::ToolCall,
                        &tool_call_payload(&call)
                            .map_err(|source| TurnLoopError::PayloadEncode { source })?,
                        now(),
                    )
                    .await
                    .map_err(TurnLoopError::EntryTree)?;
                self.engine.events.emit(SessionEvent::ToolCallStarted {
                    ordinal: entry.ordinal,
                    call_id: call.call_id.clone(),
                    tool_name: call.tool_name.clone(),
                    operation: call.arguments.clone(),
                });
                let tool_start = now();
                self.engine.debug_log.record(
                    tool_start,
                    DebugEventKind::ToolDispatched {
                        entry_ordinal: entry.ordinal.0,
                        call_id: call.call_id.clone(),
                        tool_name: call.tool_name.clone(),
                    },
                );
                let mut result = if let Some(reason) =
                    super::hooks::before_tool_call(&self.engine, &call.tool_name, &call.arguments)
                        .await
                {
                    hook_denied_result(&call, &reason)
                } else {
                    let progress =
                        ToolProgress::new(Arc::clone(&self.engine.events), call.call_id.clone());
                    let context = ToolCallContext {
                        call_entry: entry.ordinal,
                        now: now(),
                        interrupt: Arc::clone(&self.engine.interrupt_state),
                        approval: self.engine.approval.approver(),
                        output: &self.engine.output_recorder,
                        progress,
                    };
                    let result = self.engine.tools.execute(&call, &context).await;
                    super::hooks::after_tool_result(&self.engine, &call.tool_name, &result).await;
                    result
                };
                for notice in self.engine.approval.drain_notices() {
                    result.bounded_output = Some(match result.bounded_output.take() {
                        Some(text) => format!("{notice}\n{text}"),
                        None => notice,
                    });
                }
                let result_entry = self
                    .engine
                    .entry_tree
                    .append(
                        EntryKind::ToolResult,
                        &tool_result_payload(&result)
                            .map_err(|source| TurnLoopError::PayloadEncode { source })?,
                        now(),
                    )
                    .await
                    .map_err(TurnLoopError::EntryTree)?;
                let result_ts = now();
                let tool_duration_ms = result_ts.0.saturating_sub(tool_start.0).max(0) as u64;
                self.engine.events.emit(SessionEvent::ToolResultStored {
                    ordinal: result_entry.ordinal,
                    call_id: result.call_id.clone(),
                    tool_name: result.tool_name.clone(),
                    outcome: tool_outcome(&result),
                    bounded_output: result.bounded_output.clone(),
                    output_file: result.output_file.as_ref().map(|file| file.path.clone()),
                    duration_ms: tool_duration_ms,
                });
                self.engine.debug_log.record(
                    result_ts,
                    DebugEventKind::ToolCompleted {
                        entry_ordinal: result_entry.ordinal.0,
                        call_id: result.call_id.clone(),
                        tool_name: result.tool_name.clone(),
                        location: match result.execution_location {
                            ExecutionLocation::Host => "host".to_owned(),
                            ExecutionLocation::Sandbox => "sandbox".to_owned(),
                        },
                        outcome: tool_outcome_name(&result).to_owned(),
                        effect_outcome: effect_outcome_name(result.effect_outcome).to_owned(),
                        exit_code: result.exit_code,
                        termination: result.termination.map(termination_name).map(str::to_owned),
                        output_file_id: result
                            .output_file
                            .as_ref()
                            .map(|file| file.output_file_id.as_str().to_owned()),
                        duration_ms: tool_duration_ms,
                    },
                );
                leaf = result_entry.ordinal;
                if matches!(result.termination, Some(Termination::Interrupted)) {
                    interrupted = true;
                    break;
                }
            }
            if interrupted {
                return Ok(None);
            }
            let claimed_at_step = self
                .engine
                .input_admission
                .claim_pending_inputs(now())
                .await
                .map_err(TurnLoopError::InputAdmission)?;
            for input in claimed_at_step {
                leaf = input.entry.ordinal;
                user_entries.push(input.entry);
            }
        }
    }

    async fn context_start(
        &self,
        leaf: EntryOrdinal,
        now: TimestampMs,
    ) -> Result<EntryOrdinal, TurnLoopError> {
        let open = self
            .engine
            .live_contexts
            .open_live_context()
            .await
            .map_err(TurnLoopError::LiveContext)?;
        let floor = open
            .as_ref()
            .map(|context| context.start_entry)
            .unwrap_or(EntryOrdinal(0));
        let entries = chain_entries(&self.engine.entry_tree, leaf, floor).await?;
        let latest_summary = entries
            .iter()
            .rev()
            .find(|entry| entry.kind == EntryKind::CompactionSummary)
            .map(|entry| entry.ordinal);
        if let Some(open) = open {
            // A summary appended before a crash mid-bracket: advance the
            // context to it instead of rebuilding from the root.
            if let Some(summary) = latest_summary.filter(|summary| *summary > open.start_entry) {
                self.engine
                    .live_contexts
                    .complete(open.sequence, now)
                    .await
                    .map_err(TurnLoopError::LiveContext)?;
                self.engine
                    .live_contexts
                    .start(summary, ContextReason::Compaction, now)
                    .await
                    .map_err(TurnLoopError::LiveContext)?;
                return Ok(summary);
            }
            return Ok(open.start_entry);
        }
        if let Some(summary) = latest_summary {
            self.engine
                .live_contexts
                .start(summary, ContextReason::Compaction, now)
                .await
                .map_err(TurnLoopError::LiveContext)?;
            return Ok(summary);
        }
        let root = chain_root(&self.engine.entry_tree, leaf).await?;
        self.engine
            .live_contexts
            .start(root, ContextReason::Creation, now)
            .await
            .map_err(TurnLoopError::LiveContext)?;
        Ok(root)
    }

    async fn compact_at_boundary(
        &self,
        boundary: EntryOrdinal,
        start: EntryOrdinal,
        now: &mut (dyn FnMut() -> TimestampMs + Send),
    ) -> Result<(), TurnLoopError> {
        let pending = self
            .engine
            .pending_compaction
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        let trigger = match pending {
            Some(instructions) => Trigger::Manual(instructions),
            None => Trigger::Auto,
        };
        let outcome =
            compaction_pass::run_pass(&self.engine, boundary, start, trigger, now).await?;
        if let CompactionOutcome::Failed { reason } = outcome {
            self.engine
                .events
                .emit(SessionEvent::CompactionFailed { message: reason });
        }
        Ok(())
    }

    /// Session usage totals derived from the stored request rows: token sums
    /// per kind, the reported cached share and the average output rate.
    pub async fn usage_totals(&self) -> Result<UsageTotals, TurnLoopError> {
        let rows = self.engine.usage.all().await.map_err(TurnLoopError::Session)?;
        Ok(usage_totals(&rows))
    }

    /// The read-only context view: the same request a turn would send, its
    /// sections and free space. It makes no provider request and writes no
    /// record.
    pub async fn context_report(&self) -> Result<ContextReport, TurnLoopError> {
        let leaf = self
            .engine
            .entry_tree
            .active_leaf()
            .await
            .map_err(TurnLoopError::EntryTree)?;
        let plan = self
            .engine
            .plan
            .entries()
            .await
            .map_err(TurnLoopError::SessionPlan)?;
        let memory = self.engine.memory.index().await.unwrap_or_default();
        let skills_catalog = if self.engine.child_prompt.is_none() {
            skills::discover(
                &self.engine.workspace_root,
                self.engine.extension_home.as_deref(),
            )
        } else {
            skills::SkillCatalog::default()
        };
        let skills_present = self.engine.child_prompt.is_none() && !skills_catalog.is_empty();
        let start = self
            .engine
            .live_contexts
            .open_live_context()
            .await
            .map_err(TurnLoopError::LiveContext)?
            .map(|open| open.start_entry)
            .unwrap_or(EntryOrdinal(0));
        let entries = match leaf {
            Some(leaf) => chain_entries(&self.engine.entry_tree, leaf, start).await?,
            None => Vec::new(),
        };
        let request = match leaf {
            Some(leaf) => assemble_request(&self.engine, leaf, start, &plan).await?,
            None => {
                let mut system = Vec::new();
                if let Some(prompt) = &self.engine.child_prompt {
                    system.push(prompt.clone());
                } else {
                    if skills_present {
                        system.push(render_skills_section(&skills_catalog));
                    }
                    if !memory.is_empty() {
                        system.push(render_memory_section(&memory));
                    }
                    if !plan.is_empty() {
                        system.push(render_plan_section(&plan));
                    }
                    system.push(render_catalog_section(&parent_catalog(
                        &self.engine.configuration.get(),
                    )));
                }
                ModelRequest {
                    model: self
                        .engine
                        .model
                        .read()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .clone(),
                    thinking: self.engine.thinking,
                    system,
                    tools: self.engine.tools.definitions(),
                    ..Default::default()
                }
            }
        };
        let mut baseline = None;
        if let Some(row) = self
            .engine
            .usage
            .last_turn()
            .await
            .map_err(TurnLoopError::Session)?
            && let (Some(usage), Some(reported_leaf)) = (row.usage, row.leaf)
        {
            let last_summary = entries
                .iter()
                .rev()
                .find(|entry| entry.kind == EntryKind::CompactionSummary)
                .map(|entry| entry.ordinal);
            if last_summary.is_none_or(|summary| reported_leaf >= summary)
                && let Some(position) = entries
                    .iter()
                    .position(|entry| entry.ordinal == reported_leaf)
            {
                baseline = Some(UsageBaseline {
                    reported: usage,
                    trailing_estimate: estimate_entries(&entries[position + 1..]),
                });
            }
        }
        let (window, _) = compaction_pass::model_window(&self.engine).await;
        Ok(assemble_context_report(
            &request,
            skills_present,
            self.engine.child_prompt.is_none() && !memory.is_empty(),
            self.engine.child_prompt.is_none() && !plan.is_empty(),
            self.engine.child_prompt.is_none(),
            self.engine.child_prompt.is_some(),
            baseline,
            window,
        ))
    }

    /// A display-only side question over a copy of the current request view.
    /// It runs concurrently with a turn, records auxiliary usage and creates
    /// no session entry; `cancel` stops it and keeps the usage spent so far.
    pub async fn side_request(
        &self,
        question: &str,
        events: UnboundedSender<ModelStreamEvent>,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        now: &mut (dyn FnMut() -> TimestampMs + Send),
    ) -> Result<SideAnswer, TurnLoopError> {
        side_request::run(&self.engine, question, events, cancel, now).await
    }

    /// The user's `/subtask`: runs a child foreground and records its report
    /// as parent history, or parks until the next completed boundary while a
    /// turn runs.
    pub async fn request_subtask(
        &self,
        request: super::subtask::SubtaskRequest,
        now: TimestampMs,
    ) -> Result<super::subtask::SubtaskOutcome, TurnLoopError> {
        if self.engine.turn_active.load(Ordering::Relaxed) {
            super::subtask::park(&self.engine, request);
            return Ok(super::subtask::SubtaskOutcome::Pending);
        }
        super::subtask::run(&self.engine, &request, now).await
    }

    /// The user's `/workflow`: runs or resumes a workflow over the session's
    /// child registry. User and project scripts are trusted at discovery; the
    /// script approval belongs to the model-authored tool path.
    #[allow(clippy::too_many_arguments)]
    pub async fn run_workflow(
        &self,
        name: &str,
        origin: crate::workflows::WorkflowOrigin,
        script: &str,
        arguments: serde_json::Value,
        budget_tokens: Option<u64>,
        resume: Option<crate::session_events::WorkflowRunId>,
        now: TimestampMs,
    ) -> Result<crate::workflows::WorkflowOutcome, TurnLoopError> {
        let unavailable = || {
            TurnLoopError::Workflows(crate::workflows::WorkflowsError::Script {
                detail: "delegation is unavailable in this session".to_owned(),
            })
        };
        let Some(children) = &self.engine.children else {
            return Err(unavailable());
        };
        let Some(factory) = &self.engine.provider_factory else {
            return Err(unavailable());
        };
        let call_entry = match self
            .engine
            .entry_tree
            .active_leaf()
            .await
            .map_err(TurnLoopError::EntryTree)?
        {
            Some(leaf) => leaf,
            None => {
                self.engine
                    .entry_tree
                    .append(
                        EntryKind::UserMessage,
                        &text_payload(&format!("/workflow {name}"))
                            .map_err(TurnLoopError::EntryTree)?,
                        now,
                    )
                    .await
                    .map_err(TurnLoopError::EntryTree)?
                    .ordinal
            }
        };
        crate::workflows::run(crate::workflows::WorkflowRun {
            run_id: resume,
            name: name.to_owned(),
            origin,
            script: script.to_owned(),
            arguments,
            backend: None,
            budget_tokens,
            approver: self.engine.approval.approver(),
            call_entry,
            spawner: Arc::clone(children) as Arc<dyn crate::agents::ChildSpawner>,
            configuration: self.engine.configuration.clone(),
            catalog: self.engine.catalog.clone(),
            providers: factory.providers().clone(),
            database: self.engine.database.clone(),
            events: Arc::clone(&self.engine.events),
            interrupt: Arc::clone(&self.engine.interrupt_state),
            now,
        })
        .await
        .map_err(TurnLoopError::Workflows)
    }

    pub async fn run_research(
        &self,
        mut launch: crate::research::ResearchLaunch,
        now: TimestampMs,
    ) -> Result<crate::research::ResearchOutcome, TurnLoopError> {
        let call_entry = match self
            .engine
            .entry_tree
            .active_leaf()
            .await
            .map_err(TurnLoopError::EntryTree)?
        {
            Some(leaf) => leaf,
            None => {
                let prompt_line = launch
                    .question
                    .as_deref()
                    .map(|q| format!("/research {q}"))
                    .or_else(|| {
                        launch
                            .resume
                            .as_ref()
                            .map(|id| format!("/research resume {}", id.as_str()))
                    })
                    .unwrap_or_else(|| "/research".to_owned());
                self.engine
                    .entry_tree
                    .append(
                        EntryKind::UserMessage,
                        &text_payload(&prompt_line).map_err(TurnLoopError::EntryTree)?,
                        now,
                    )
                    .await
                    .map_err(TurnLoopError::EntryTree)?
                    .ordinal
            }
        };
        if launch.parent_session_id.is_none() {
            launch.parent_session_id = Some(self.engine.database.id().clone());
        }
        let model = self
            .engine
            .model
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let usage_recorder: Arc<dyn crate::research::ResearchUsageRecorder> =
            Arc::new(super::engine::SessionResearchUsageRecorder::new(
                self.engine.usage.clone(),
            ));
        crate::research::run(crate::research::ResearchRunRequest {
            workspace_root: self.engine.workspace_root.clone(),
            launch,
            provider: Arc::clone(&self.engine.provider),
            model,
            thinking: self.engine.thinking,
            provider_factory: self.engine.provider_factory.clone(),
            configuration: self.engine.configuration.clone(),
            tools: Arc::clone(&self.engine.research_tools),
            approver: self.engine.approval.approver(),
            call_entry,
            output: &self.engine.output_recorder,
            events: Arc::clone(&self.engine.events),
            usage_recorder: Some(usage_recorder),
            interrupt: Arc::clone(&self.engine.interrupt_state),
            now,
        })
        .await
        .map_err(TurnLoopError::Research)
    }

    pub async fn list_research_runs(&self) -> Vec<crate::research::ResearchListing> {
        crate::research::list_research_runs(&self.engine.workspace_root).await
    }

    pub async fn read_research_passage(
        &self,
        run_id: &crate::session_events::ResearchRunId,
        passage_id: &crate::research::PassageId,
    ) -> Result<crate::research::RetainedPassage, TurnLoopError> {
        crate::research::read_retained_passage(&self.engine.workspace_root, run_id, passage_id)
            .await
            .map_err(TurnLoopError::Research)
    }

    /// Manual compaction: applied at the next completed interaction boundary
    /// while a turn runs, or immediately when the session is idle.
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
        compaction_pass::run_pass(&self.engine, leaf, start, Trigger::Manual(instructions), now)
            .await
    }
}

/// The active chain from `start` to `leaf` in ordinal order.
pub(super) async fn chain_entries(
    entry_tree: &EntryTree,
    leaf: EntryOrdinal,
    start: EntryOrdinal,
) -> Result<Vec<MessageEntry>, TurnLoopError> {
    let mut walked = Vec::new();
    let mut current = Some(leaf);
    while let Some(ordinal) = current {
        if ordinal < start {
            break;
        }
        let entry = entry_tree
            .entry(ordinal)
            .await
            .map_err(TurnLoopError::EntryTree)?
            .ok_or(TurnLoopError::EntryTree(
                EntryTreeError::InvalidTranscript { ordinal },
            ))?;
        current = entry.parent;
        walked.push(entry);
    }
    walked.reverse();
    Ok(walked)
}

/// The request view a turn sends: assembled from the records with the masking
/// plan applied, bound to the session model, thinking and tool set.
pub(super) async fn assemble_request(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    start: EntryOrdinal,
    plan: &[PlanEntry],
) -> Result<ModelRequest, TurnLoopError> {
    let entries = chain_entries(&engine.entry_tree, leaf, start).await?;
    let mask: MaskPlan = plan_mask(&entries);
    let memory = engine.memory.index().await.unwrap_or_default();
    let skills_section = if engine.child_prompt.is_none() {
        let catalog = skills::discover(&engine.workspace_root, engine.extension_home.as_deref());
        (!catalog.is_empty()).then(|| render_skills_section(&catalog))
    } else {
        None
    };
    let catalog = if engine.child_prompt.is_none() {
        Some(render_catalog_section(&parent_catalog(
            &engine.configuration.get(),
        )))
    } else {
        None
    };
    let sections = PrefixSections {
        skills: skills_section.as_deref(),
        memory: &memory,
        plan,
        catalog: catalog.as_deref(),
        agent_prompt: engine.child_prompt.as_deref(),
    };
    let mut request = build(
        &engine.entry_tree,
        &engine.output_files,
        &engine.workspace_root,
        leaf,
        start,
        &sections,
        &mask,
    )
    .await
    .map_err(TurnLoopError::RequestConstruction)?;
    request.model = engine
        .model
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    request.thinking = engine.thinking;
    request.tools = engine.tools.definitions();
    Ok(request)
}

struct TurnActiveGuard(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Drop for TurnActiveGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

fn tool_outcome(result: &ToolResult) -> ToolOutcome {
    if matches!(result.termination, Some(Termination::Interrupted)) {
        return ToolOutcome::Interrupted;
    }
    match result.execution_outcome {
        ExecutionOutcome::Completed => ToolOutcome::Completed,
        ExecutionOutcome::Running => ToolOutcome::Running,
        ExecutionOutcome::Failed => ToolOutcome::Failed,
        ExecutionOutcome::Rejected => ToolOutcome::Rejected,
        ExecutionOutcome::Unknown => ToolOutcome::Unknown,
    }
}

fn tool_outcome_name(result: &ToolResult) -> &'static str {
    match tool_outcome(result) {
        ToolOutcome::Completed => "completed",
        ToolOutcome::Running => "running",
        ToolOutcome::Failed => "failed",
        ToolOutcome::Rejected => "rejected",
        ToolOutcome::Interrupted => "interrupted",
        ToolOutcome::Unknown => "unknown",
    }
}

fn effect_outcome_name(outcome: EffectOutcome) -> &'static str {
    match outcome {
        EffectOutcome::None => "none",
        EffectOutcome::Committed => "committed",
        EffectOutcome::Partial => "partial",
        EffectOutcome::Possible => "possible",
        EffectOutcome::Unknown => "unknown",
    }
}

fn termination_name(termination: Termination) -> &'static str {
    match termination {
        Termination::TimedOut { .. } => "timed_out",
        Termination::Interrupted => "interrupted",
        Termination::Signaled { .. } => "signaled",
    }
}

fn hook_denied_result(call: &crate::provider::ToolCall, reason: &str) -> ToolResult {
    ToolResult {
        execution_location: ExecutionLocation::Host,
        call_id: call.call_id.clone(),
        tool_name: call.tool_name.clone(),
        operation: call.arguments.clone(),
        execution_outcome: ExecutionOutcome::Rejected,
        effect_outcome: EffectOutcome::None,
        termination: None,
        exit_code: None,
        bounded_output: Some(reason.to_owned()),
        omission: None,
        output_file: None,
        output_unavailable: false,
        served: None,
        files: None,
        edit_mode: None,
        image: None,
        task: None,
        child: None,
    }
}

async fn chain_root(
    entry_tree: &EntryTree,
    leaf: EntryOrdinal,
) -> Result<EntryOrdinal, TurnLoopError> {
    let mut current = leaf;
    loop {
        let entry = entry_tree
            .entry(current)
            .await
            .map_err(TurnLoopError::EntryTree)?
            .ok_or(TurnLoopError::EntryTree(
                EntryTreeError::InvalidTranscript { ordinal: current },
            ))?;
        match entry.parent {
            Some(parent) => current = parent,
            None => return Ok(current),
        }
    }
}
