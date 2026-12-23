use std::{
    sync::Arc,
    time::Duration,
};

use tokio::time::{Instant, MissedTickBehavior};

use crate::{
    entry_tree::{
        EntryKind, EntryOrdinal, MessageEntry, PartialAssistantPayload, partial_assistant_payload,
        text_payload,
    },
    input_admission::ClaimedInput,
    provider::{ModelResponse, ModelStreamEvent, Provider, ProviderError, ProviderErrorKind, ToolCall},
    session::ensure_title,
    session_debug_log::{CacheOutcome, DebugEventKind},
    session_events::{RequestKind, SessionEvent, ToolOutcome, ToolProgress},
    store::TimestampMs,
    tools::{
        EffectOutcome, ExecutionLocation, ExecutionOutcome, Termination, ToolCallContext,
        ToolResult, interrupted_tool_result, tool_call_payload, tool_result_payload,
    },
};

const PARTIAL_FLUSH_INTERVAL: Duration = Duration::from_secs(1);
const PARTIAL_FLUSH_BYTES: usize = 4 * 1024;
const STREAM_CANCEL_GRACE: Duration = Duration::from_millis(500);
const TOOL_CANCEL_GRACE: Duration = Duration::from_secs(2);

struct DraftState {
    ordinal: Option<EntryOrdinal>,
    text: String,
    thinking: String,
    last_flushed_len: usize,
    last_flush: Instant,
}

impl DraftState {
    fn new() -> Self {
        Self {
            ordinal: None,
            text: String::new(),
            thinking: String::new(),
            last_flushed_len: 0,
            last_flush: Instant::now(),
        }
    }

    fn total_len(&self) -> usize {
        self.text.len().saturating_add(self.thinking.len())
    }

    fn has_content(&self) -> bool {
        !self.text.trim().is_empty() || !self.thinking.trim().is_empty()
    }

    fn is_dirty(&self) -> bool {
        self.total_len() > self.last_flushed_len
    }

    async fn flush(&mut self, entry_tree: &crate::entry_tree::EntryTree, now: TimestampMs) {
        if !self.has_content() || !self.is_dirty() {
            return;
        }
        let payload = PartialAssistantPayload {
            text: self.text.clone(),
            thinking: self.thinking.clone(),
        };
        let Ok(encoded) = partial_assistant_payload(&payload) else {
            return;
        };
        let saved = match self.ordinal {
            Some(ordinal) => entry_tree
                .update_partial(ordinal, &encoded, now)
                .await
                .unwrap_or(false),
            None => match entry_tree
                .append(EntryKind::PartialAssistant, &encoded, now)
                .await
            {
                Ok(entry) => {
                    self.ordinal = Some(entry.ordinal);
                    true
                }
                Err(_) => false,
            },
        };
        if saved {
            self.last_flushed_len = self.total_len();
            self.last_flush = Instant::now();
        }
    }
}

struct StepResponse {
    response: ModelResponse,
    draft_ordinal: Option<EntryOrdinal>,
    request_model: String,
    request_leaf: EntryOrdinal,
    duration_ms: u64,
}

enum StreamOutcome {
    Completed(Result<ModelResponse, ProviderError>),
    Cancelled,
}

use super::{
    compaction_pass::{self, CompactionOutcome, Trigger},
    completed_turn::CompletedTurn,
    context::ContextReason,
    engine::SessionEngine,
    error::TurnLoopError,
    hooks,
    request_assembly::{assemble_request, chain_entries, chain_root},
    subtask,
};

pub(super) async fn rebuild_memory(engine: &SessionEngine) {
    match engine.memory.rebuild().await {
        Ok(()) => engine.context_cache.invalidate_memory(),
        Err(error) => {
            let message = error.to_string();
            engine.debug_log.record(
                crate::tools::tasks::current_timestamp(),
                DebugEventKind::Error {
                    operation: "memory_rebuild".to_owned(),
                    context: None,
                    message: message.clone(),
                },
            );
            engine
                .events
                .emit(SessionEvent::MemoryRebuildFailed { message });
        }
    }
}

pub(super) async fn run_turn(
    engine: &SessionEngine,
    claimed: Vec<ClaimedInput>,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<Option<CompletedTurn>, TurnLoopError> {
    engine.context_cache.invalidate_prefix();
    if engine.child_prompt.is_none() {
        engine.events.emit(SessionEvent::TurnStarted);
    }
    let mut user_entries: Vec<MessageEntry> =
        claimed.iter().map(|input| input.entry.clone()).collect();
    for entry in &user_entries {
        engine.context_cache.push_entry(entry.clone());
    }
    let mut leaf = claimed[claimed.len() - 1].entry.ordinal;
    let start = context_start(engine, leaf, now()).await?;
    ensure_session_title(engine, now()).await?;
    loop {
        if engine.interrupt_signal.is_requested() {
            return Ok(None);
        }
        let Some(step) = execute_model_step(engine, leaf, start, now).await? else {
            return Ok(None);
        };
        let StepResponse {
            response,
            draft_ordinal,
            request_model,
            request_leaf,
            duration_ms,
        } = step;
        let ModelResponse {
            text,
            tool_calls,
            usage,
            finish_reason: _,
            reasoning,
            protocol: _,
            thinking_level: _,
        } = response;
        if tool_calls.is_empty() {
            let text = text.unwrap_or_default();
            let assistant_entry = persist_assistant_completion(
                engine,
                draft_ordinal,
                &reasoning,
                Some(&text),
                true,
                now,
            )
            .await?;
            let Some(assistant_entry) = assistant_entry else {
                return Ok(None);
            };
            leaf = assistant_entry.ordinal;
            record_turn_usage_best_effort(
                engine,
                &request_model,
                request_leaf,
                usage,
                duration_ms,
                now(),
            )
            .await;
            let boundary_entry = append_entry(engine, EntryKind::TurnBoundary, "{}", now()).await?;
            engine.events.emit(SessionEvent::TurnBoundary {
                ordinal: boundary_entry.ordinal,
            });
            if let Err(error) = compact_at_boundary(engine, boundary_entry.ordinal, start, now).await
            {
                let message = error.to_string();
                engine.debug_log.record(
                    now(),
                    DebugEventKind::Error {
                        operation: "compact_at_boundary".to_owned(),
                        context: Some(format!("boundary={}", boundary_entry.ordinal.0)),
                        message: message.clone(),
                    },
                );
                engine
                    .events
                    .emit(SessionEvent::CompactionFailed { message });
            }
            let _ = leaf;
            subtask::run_pending(engine, now()).await?;
            rebuild_memory(engine).await;
            return Ok(Some(CompletedTurn {
                user_entries,
                assistant_entry,
                boundary_entry,
            }));
        }
        let assistant_entry = persist_assistant_completion(
            engine,
            draft_ordinal,
            &reasoning,
            text.as_deref().filter(|value| !value.is_empty()),
            false,
            now,
        )
        .await?;
        if let Some(entry) = assistant_entry {
            leaf = entry.ordinal;
        } else if !reasoning.is_empty() {
            leaf = engine
                .entry_tree
                .active_leaf()
                .await
                .map_err(TurnLoopError::EntryTree)?
                .unwrap_or(leaf);
        }
        record_turn_usage_best_effort(
            engine,
            &request_model,
            request_leaf,
            usage,
            duration_ms,
            now(),
        )
        .await;
        let Some(next_leaf) = execute_tool_batch(engine, tool_calls, leaf, now).await? else {
            return Ok(None);
        };
        leaf = next_leaf;
        let claimed_at_step = engine
            .input_admission
            .claim_pending_inputs(now())
            .await
            .map_err(TurnLoopError::InputAdmission)?;
        for input in claimed_at_step {
            engine.context_cache.push_entry(input.entry.clone());
            leaf = input.entry.ordinal;
            user_entries.push(input.entry);
        }
    }
}

async fn append_entry(
    engine: &SessionEngine,
    kind: EntryKind,
    payload: &str,
    now: TimestampMs,
) -> Result<MessageEntry, TurnLoopError> {
    let entry = engine
        .entry_tree
        .append(kind, payload, now)
        .await
        .map_err(TurnLoopError::EntryTree)?;
    engine.context_cache.push_entry(entry.clone());
    Ok(entry)
}

async fn ensure_session_title(
    engine: &SessionEngine,
    now: TimestampMs,
) -> Result<(), TurnLoopError> {
    let first_user_text = if engine
        .session
        .metadata()
        .await
        .map_err(TurnLoopError::Session)?
        .title
        .is_none()
    {
        engine
            .entry_tree
            .first_user_text()
            .await
            .map_err(TurnLoopError::EntryTree)?
    } else {
        None
    };
    ensure_title(&engine.session, first_user_text.as_deref(), now)
        .await
        .map_err(TurnLoopError::Session)
}

async fn persist_assistant_completion(
    engine: &SessionEngine,
    draft_ordinal: Option<EntryOrdinal>,
    reasoning: &[crate::provider::ReasoningBlock],
    text: Option<&str>,
    always_emit_message: bool,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<Option<MessageEntry>, TurnLoopError> {
    let can_promote_in_place = draft_ordinal.is_some()
        && reasoning.is_empty()
        && text.is_some_and(|value| !value.is_empty());
    if can_promote_in_place
        && let (Some(ordinal), Some(text)) = (draft_ordinal, text)
    {
        let payload = text_payload(text).map_err(TurnLoopError::EntryTree)?;
        if let Some(entry) = engine
            .entry_tree
            .promote_partial(ordinal, EntryKind::AssistantMessage, &payload, now())
            .await
            .map_err(TurnLoopError::EntryTree)?
        {
            engine.context_cache.push_entry(entry.clone());
            engine.events.emit(SessionEvent::AssistantMessage {
                ordinal: entry.ordinal,
                text: text.to_owned(),
            });
            return Ok(Some(entry));
        }
    }
    if let Some(ordinal) = draft_ordinal {
        engine
            .entry_tree
            .discard_partial_leaf(ordinal, now())
            .await
            .map_err(TurnLoopError::EntryTree)?;
    }
    if !reasoning.is_empty() {
        let reasoning_payload = serde_json::to_string(reasoning)
            .map_err(|source| TurnLoopError::PayloadEncode { source })?;
        append_entry(
            engine,
            EntryKind::AssistantReasoning,
            &reasoning_payload,
            now(),
        )
        .await?;
    }
    if always_emit_message || text.is_some() {
        let value = text.unwrap_or_default();
        let entry = append_entry(
            engine,
            EntryKind::AssistantMessage,
            &text_payload(value).map_err(TurnLoopError::EntryTree)?,
            now(),
        )
        .await?;
        engine.events.emit(SessionEvent::AssistantMessage {
            ordinal: entry.ordinal,
            text: value.to_owned(),
        });
        return Ok(Some(entry));
    }
    Ok(None)
}

pub(super) struct UsageRecordInput<'a> {
    pub usage_store: &'a crate::session::RequestUsages,
    pub kind: RequestKind,
    pub model: &'a str,
    pub leaf: Option<EntryOrdinal>,
    pub usage: Option<crate::provider::Usage>,
    pub duration_ms: u64,
    pub now: TimestampMs,
    pub emit_completed: bool,
}

pub(super) async fn record_usage_best_effort(engine: &SessionEngine, record: UsageRecordInput<'_>) {
    let UsageRecordInput {
        usage_store,
        kind,
        model,
        leaf,
        usage,
        duration_ms,
        now,
        emit_completed,
    } = record;
    if let Err(error) = usage_store
        .record(kind, model, leaf, usage, duration_ms, now)
        .await
    {
        let message = error.to_string();
        engine.debug_log.record(
            now,
            DebugEventKind::Error {
                operation: "usage_record".to_owned(),
                context: Some(format!("{}:{model}", kind.as_str())),
                message: message.clone(),
            },
        );
        engine.events.emit(SessionEvent::Diagnostic {
            source: "usage".to_owned(),
            message,
        });
    }
    if emit_completed {
        engine.events.emit(SessionEvent::RequestCompleted {
            kind,
            usage,
            duration_ms,
        });
    }
}

async fn record_turn_usage_best_effort(
    engine: &SessionEngine,
    model: &str,
    leaf: EntryOrdinal,
    usage: Option<crate::provider::Usage>,
    duration_ms: u64,
    now: TimestampMs,
) {
    record_usage_best_effort(
        engine,
        UsageRecordInput {
            usage_store: &engine.usage,
            kind: RequestKind::Turn,
            model,
            leaf: Some(leaf),
            usage,
            duration_ms,
            now,
            emit_completed: true,
        },
    )
    .await;
    if let Some(parent_usage) = &engine.parent_usage {
        record_usage_best_effort(
            engine,
            UsageRecordInput {
                usage_store: parent_usage,
                kind: RequestKind::Child,
                model,
                leaf: None,
                usage,
                duration_ms,
                now,
                emit_completed: false,
            },
        )
        .await;
    }
}

async fn execute_model_step(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    start: EntryOrdinal,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<Option<StepResponse>, TurnLoopError> {
    let plan = engine
        .plan
        .entries()
        .await
        .map_err(TurnLoopError::SessionPlan)?;
    let request = assemble_request(engine, leaf, start, &plan).await?;
    let request_start = now();
    let (stream_tx, mut stream_rx) = tokio::sync::mpsc::unbounded_channel();
    let sink = Arc::clone(&engine.events);
    let checkpoint_tree = engine.entry_tree.clone();
    let relay = tokio::spawn(async move {
        let mut draft = DraftState::new();
        let mut ticker = tokio::time::interval(PARTIAL_FLUSH_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        ticker.tick().await;
        loop {
            tokio::select! {
                biased;
                event = stream_rx.recv() => match event {
                    Some(ModelStreamEvent::TextDelta(delta)) => {
                        draft.text.push_str(&delta);
                        sink.emit(SessionEvent::AssistantTextDelta { delta });
                        if draft.total_len().saturating_sub(draft.last_flushed_len) >= PARTIAL_FLUSH_BYTES
                            || draft.last_flush.elapsed() >= PARTIAL_FLUSH_INTERVAL
                        {
                            draft.flush(&checkpoint_tree, crate::tools::tasks::current_timestamp()).await;
                        }
                    }
                    Some(ModelStreamEvent::ThinkingDelta(delta)) => {
                        draft.thinking.push_str(&delta);
                        sink.emit(SessionEvent::AssistantThinkingDelta { delta });
                        if draft.total_len().saturating_sub(draft.last_flushed_len) >= PARTIAL_FLUSH_BYTES
                            || draft.last_flush.elapsed() >= PARTIAL_FLUSH_INTERVAL
                        {
                            draft.flush(&checkpoint_tree, crate::tools::tasks::current_timestamp()).await;
                        }
                    }
                    Some(ModelStreamEvent::ToolCallDelta {
                        index,
                        call_id,
                        tool_name,
                        arguments_delta,
                    }) => {
                        sink.emit(SessionEvent::ToolCallDelta {
                            index,
                            call_id,
                            tool_name,
                            arguments_delta,
                        });
                    }
                    Some(ModelStreamEvent::Usage(_)) => {}
                    None => break,
                },
                _ = ticker.tick() => {
                    draft.flush(&checkpoint_tree, crate::tools::tasks::current_timestamp()).await;
                }
            }
        }
        draft
    });
    let cancel = engine.interrupt_signal.token();
    let outcome = {
        let mut complete_future = Box::pin(engine.provider.complete_stream(
            &request,
            stream_tx,
            cancel.clone(),
        ));
        tokio::select! {
            biased;
            result = &mut complete_future => StreamOutcome::Completed(result),
            _ = cancel.cancelled() => {
                match tokio::time::timeout(STREAM_CANCEL_GRACE, &mut complete_future).await {
                    Ok(result) => StreamOutcome::Completed(result),
                    Err(_) => StreamOutcome::Cancelled,
                }
            }
        }
    };
    let mut draft = relay.await.unwrap_or_else(|_| DraftState::new());
    let duration_ms = now().0.saturating_sub(request_start.0).max(0) as u64;
    let response = match outcome {
        StreamOutcome::Completed(Ok(response)) => {
            let usage = response.usage;
            engine.debug_log.record(
                now(),
                DebugEventKind::ProviderRequested {
                    purpose: "turn".to_owned(),
                    model: request.model.clone(),
                    protocol: response.protocol.clone(),
                    thinking_level: response.thinking_level.clone(),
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
        StreamOutcome::Cancelled => {
            draft.flush(&engine.entry_tree, now()).await;
            if draft.ordinal.is_some() {
                engine.context_cache.invalidate_branch();
            }
            return Ok(None);
        }
        StreamOutcome::Completed(Err(error)) if error.kind == ProviderErrorKind::Cancelled => {
            draft.flush(&engine.entry_tree, now()).await;
            if draft.ordinal.is_some() {
                engine.context_cache.invalidate_branch();
            }
            return Ok(None);
        }
        StreamOutcome::Completed(Err(error)) => {
            draft.flush(&engine.entry_tree, now()).await;
            if draft.ordinal.is_some() {
                engine.context_cache.invalidate_branch();
            }
            engine.debug_log.record(
                now(),
                DebugEventKind::ProviderRequested {
                    purpose: "turn".to_owned(),
                    model: request.model.clone(),
                    protocol: error.protocol.clone(),
                    thinking_level: error.thinking_level.clone(),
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
            engine.debug_log.record(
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
    Ok(Some(StepResponse {
        response,
        draft_ordinal: draft.ordinal,
        request_model: request.model,
        request_leaf: leaf,
        duration_ms,
    }))
}

async fn execute_tool_batch(
    engine: &SessionEngine,
    tool_calls: Vec<ToolCall>,
    mut leaf: EntryOrdinal,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<Option<EntryOrdinal>, TurnLoopError> {
    for call in tool_calls {
        if engine.interrupt_signal.is_requested() {
            return Ok(None);
        }
        let entry = append_entry(
            engine,
            EntryKind::ToolCall,
            &tool_call_payload(&call).map_err(|source| TurnLoopError::PayloadEncode { source })?,
            now(),
        )
        .await?;
        engine.events.emit(SessionEvent::ToolCallStarted {
            ordinal: entry.ordinal,
            call_id: call.call_id.clone(),
            tool_name: call.tool_name.clone(),
            operation: call.arguments.clone(),
        });
        let tool_start = now();
        engine.debug_log.record(
            tool_start,
            DebugEventKind::ToolDispatched {
                entry_ordinal: entry.ordinal.0,
                call_id: call.call_id.clone(),
                tool_name: call.tool_name.clone(),
            },
        );
        let cancel = engine.interrupt_signal.token();
        let mut result = if cancel.is_cancelled() {
            interrupted_tool_result(&call, engine.tools.execution_location(&call.tool_name))
        } else if !call.has_json_arguments() {
            rejected_tool_result(&call, rust_i18n::t!("tools.malformed_arguments").as_ref())
        } else {
            let before_denial = tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    None
                }
                denial = hooks::before_tool_call(engine, &call.tool_name, &call.arguments) => {
                    denial
                }
            };
            if cancel.is_cancelled() {
                interrupted_tool_result(&call, engine.tools.execution_location(&call.tool_name))
            } else if let Some(reason) = before_denial {
                rejected_tool_result(&call, &reason)
            } else {
                let progress = ToolProgress::new(Arc::clone(&engine.events), call.call_id.clone());
                let context = ToolCallContext {
                    call_entry: entry.ordinal,
                    now: now(),
                    interrupt: engine.interrupt_signal.flag(),
                    cancel: cancel.clone(),
                    approval: engine.approval.approver(),
                    output: &engine.output_recorder,
                    progress,
                };
                let mut exec_fut = Box::pin(engine.tools.execute(&call, &context));
                let result = tokio::select! {
                    biased;
                    result = &mut exec_fut => result,
                    _ = cancel.cancelled() => {
                        match tokio::time::timeout(TOOL_CANCEL_GRACE, &mut exec_fut).await {
                            Ok(result) => result,
                            Err(_) => interrupted_tool_result(
                                &call,
                                engine.tools.execution_location(&call.tool_name),
                            ),
                        }
                    }
                };
                if !matches!(result.termination, Some(Termination::Interrupted)) {
                    hooks::after_tool_result(engine, &call.tool_name, &result).await;
                    if call.tool_name == "memory" {
                        engine.context_cache.invalidate_memory();
                    }
                }
                result
            }
        };
        for notice in engine.approval.drain_notices() {
            result.bounded_output = Some(match result.bounded_output.take() {
                Some(text) => format!("{notice}\n{text}"),
                None => notice,
            });
        }
        let result_entry = append_entry(
            engine,
            EntryKind::ToolResult,
            &tool_result_payload(&result)
                .map_err(|source| TurnLoopError::PayloadEncode { source })?,
            now(),
        )
        .await?;
        let result_ts = now();
        let tool_duration_ms = result_ts.0.saturating_sub(tool_start.0).max(0) as u64;
        engine.events.emit(SessionEvent::ToolResultStored {
            ordinal: result_entry.ordinal,
            call_id: result.call_id.clone(),
            tool_name: result.tool_name.clone(),
            outcome: tool_outcome(&result),
            bounded_output: result.bounded_output.clone(),
            output_file: result.output_file.as_ref().map(|file| file.path.clone()),
            duration_ms: tool_duration_ms,
        });
        engine.debug_log.record(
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
            return Ok(None);
        }
    }
    Ok(Some(leaf))
}

async fn context_start(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    now: TimestampMs,
) -> Result<EntryOrdinal, TurnLoopError> {
    let open = engine
        .live_contexts
        .open_live_context()
        .await
        .map_err(TurnLoopError::LiveContext)?;
    let floor = open
        .as_ref()
        .map(|context| context.start_entry)
        .unwrap_or(EntryOrdinal(0));
    let entries = chain_entries(engine, leaf, floor).await?;
    let latest_summary = entries
        .iter()
        .rev()
        .find(|entry| entry.kind == EntryKind::CompactionSummary)
        .map(|entry| entry.ordinal);
    if let Some(open) = open {
        if let Some(summary) = latest_summary.filter(|summary| *summary > open.start_entry) {
            engine
                .live_contexts
                .complete(open.sequence, now)
                .await
                .map_err(TurnLoopError::LiveContext)?;
            engine
                .live_contexts
                .start(summary, ContextReason::Compaction, now)
                .await
                .map_err(TurnLoopError::LiveContext)?;
            engine.context_cache.invalidate_branch();
            return Ok(summary);
        }
        return Ok(open.start_entry);
    }
    if let Some(summary) = latest_summary {
        engine
            .live_contexts
            .start(summary, ContextReason::Compaction, now)
            .await
            .map_err(TurnLoopError::LiveContext)?;
        engine.context_cache.invalidate_branch();
        return Ok(summary);
    }
    let root = chain_root(&engine.entry_tree, leaf).await?;
    engine
        .live_contexts
        .start(root, ContextReason::Creation, now)
        .await
        .map_err(TurnLoopError::LiveContext)?;
    Ok(root)
}

async fn compact_at_boundary(
    engine: &SessionEngine,
    boundary: EntryOrdinal,
    start: EntryOrdinal,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<(), TurnLoopError> {
    let pending = engine
        .pending_compaction
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    let trigger = match pending {
        Some(instructions) => Trigger::Manual(instructions),
        None => Trigger::Auto,
    };
    let outcome = compaction_pass::run_pass(engine, boundary, start, trigger, now).await?;
    if let CompactionOutcome::Failed { reason } = outcome {
        engine
            .events
            .emit(SessionEvent::CompactionFailed { message: reason });
    }
    Ok(())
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

fn rejected_tool_result(call: &ToolCall, reason: &str) -> ToolResult {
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
