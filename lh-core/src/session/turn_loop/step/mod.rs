mod boundary;
mod draft;
mod model_step;
mod tool_batch;
mod usage;

use crate::{
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry, text_payload},
    input_admission::ClaimedInput,
    provider::ModelResponse,
    session::{
        ensure_title,
        turn_loop::{
            completed_turn::CompletedTurn, engine::SessionEngine, error::TurnLoopError, subtask,
        },
    },
    session_debug_log::DebugEventKind,
    session_events::SessionEvent,
    store::TimestampMs,
};

use self::{
    boundary::{compact_at_boundary, context_start},
    model_step::{StepResponse, execute_model_step},
    tool_batch::execute_tool_batch,
    usage::record_turn_usage_best_effort,
};

pub(in crate::session::turn_loop) use usage::{UsageRecordInput, record_usage_best_effort};

pub(in crate::session::turn_loop) async fn rebuild_memory(engine: &SessionEngine) {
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

pub(in crate::session::turn_loop) async fn run_turn(
    engine: &SessionEngine,
    claimed: Vec<ClaimedInput>,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<Option<CompletedTurn>, TurnLoopError> {
    let Some(last) = claimed.last() else {
        return Ok(None);
    };
    engine.context_cache.invalidate_prefix();
    if engine.child_prompt.is_none() {
        engine.events.emit(SessionEvent::TurnStarted);
    }
    let mut user_entries: Vec<MessageEntry> =
        claimed.iter().map(|input| input.entry.clone()).collect();
    for entry in &user_entries {
        engine.context_cache.push_entry(entry.clone());
    }
    let mut leaf = last.entry.ordinal;
    let start = context_start(engine, leaf, now()).await?;
    ensure_session_title(engine, now()).await?;
    loop {
        if engine.interrupt_signal.is_requested() {
            return Ok(None);
        }
        let Some(step) = execute_model_step(engine, leaf, start, now).await? else {
            return Ok(None);
        };
        if step.response.tool_calls.is_empty() {
            return complete_final_turn(engine, user_entries, step, start, now).await;
        }
        let Some(next_leaf) = run_tool_step(engine, &mut user_entries, leaf, step, now).await?
        else {
            return Ok(None);
        };
        leaf = next_leaf;
    }
}

async fn complete_final_turn(
    engine: &SessionEngine,
    user_entries: Vec<MessageEntry>,
    step: StepResponse,
    start: EntryOrdinal,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<Option<CompletedTurn>, TurnLoopError> {
    let StepResponse {
        response,
        draft_ordinal,
        request_model,
        request_leaf,
        duration_ms,
    } = step;
    let ModelResponse {
        text,
        usage,
        reasoning,
        ..
    } = response;
    let text = text.unwrap_or_default();
    let assistant_entry =
        persist_assistant_completion(engine, draft_ordinal, &reasoning, Some(&text), true, now)
            .await?;
    let Some(assistant_entry) = assistant_entry else {
        return Ok(None);
    };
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
    if let Err(error) = compact_at_boundary(engine, boundary_entry.ordinal, start, now).await {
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
    Box::pin(subtask::run_pending(engine, now())).await?;
    rebuild_memory(engine).await;
    Ok(Some(CompletedTurn {
        user_entries,
        assistant_entry,
        boundary_entry,
    }))
}

async fn run_tool_step(
    engine: &SessionEngine,
    user_entries: &mut Vec<MessageEntry>,
    mut leaf: EntryOrdinal,
    step: StepResponse,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<Option<EntryOrdinal>, TurnLoopError> {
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
        reasoning,
        ..
    } = response;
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
    Ok(Some(leaf))
}

pub(super) async fn append_entry(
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
    if can_promote_in_place && let (Some(ordinal), Some(text)) = (draft_ordinal, text) {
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
