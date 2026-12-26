mod compaction_points;
mod draft;
mod model_step;
mod tool_batch;
mod usage;

use rust_i18n::t;

use crate::{
    entry_tree::{EntryKind, EntryOrdinal, MessageEntry, entry_text, text_payload},
    input_admission::ClaimedInput,
    provider::{FinishReason, ModelResponse},
    session::{
        ensure_title,
        turn_loop::{
            completed_turn::CompletedTurn,
            context_entries::record_context_start,
            engine::SessionEngine,
            error::TurnLoopError,
            strings::{ANSWER_HIT_OUTPUT_LIMIT, ANSWER_STOPPED_BY_PROVIDER},
            subtask,
            system_prefix::check_prefix_sources_again,
        },
    },
    session_debug_log::DebugEventKind,
    session_events::SessionEvent,
    store::TimestampMs,
};

use self::{
    compaction_points::{TurnCompaction, compact_at_boundary},
    model_step::{StepResponse, execute_model_step},
    tool_batch::execute_tool_batch,
    usage::record_turn_usage_best_effort,
};

pub(in crate::session::turn_loop) use usage::record_usage_best_effort;

pub(in crate::session::turn_loop) async fn rebuild_memory(engine: &SessionEngine) {
    if let Err(error) = engine.memory.rebuild().await {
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

pub(in crate::session::turn_loop) async fn run_turn(
    engine: &SessionEngine,
    claimed: Vec<ClaimedInput>,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<Option<CompletedTurn>, TurnLoopError> {
    let Some(last) = claimed.last() else {
        return Ok(None);
    };
    check_prefix_sources_again(engine);
    if engine.child_prompt.is_none() {
        engine.events.emit(SessionEvent::TurnStarted);
    }
    announce_delivery(engine, &claimed);
    let mut user_entries: Vec<MessageEntry> =
        claimed.iter().map(|input| input.entry.clone()).collect();
    for entry in &user_entries {
        engine.context_cache.push_entry(entry.clone());
    }
    let mut leaf = last.entry.ordinal;
    record_context_start(engine, leaf, now()).await?;
    ensure_session_title(engine, now()).await?;
    let mut compaction = TurnCompaction::default();
    leaf = compaction.before_step(engine, leaf, now).await;
    loop {
        if engine.interrupt_signal.is_requested() {
            return Ok(None);
        }
        let step = match execute_model_step(engine, leaf, now).await {
            Err(TurnLoopError::Provider(error)) if compaction.can_recover_from(&error) => {
                leaf = compaction
                    .after_overflow(engine, now)
                    .await
                    .ok_or(TurnLoopError::Provider(error))?;
                continue;
            }
            outcome => outcome?,
        };
        let Some(step) = step else {
            return Ok(None);
        };
        if step.response.tool_calls.is_empty() {
            return complete_final_turn(engine, user_entries, step, now).await;
        }
        let Some(next_leaf) = run_tool_step(engine, &mut user_entries, leaf, step, now).await?
        else {
            return Ok(None);
        };
        leaf = compaction.before_step(engine, next_leaf, now).await;
    }
}

async fn complete_final_turn(
    engine: &SessionEngine,
    user_entries: Vec<MessageEntry>,
    step: StepResponse,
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
        finish_reason,
        ..
    } = response;
    let text = text.unwrap_or_default();
    let assistant_entry =
        persist_assistant_completion(engine, draft_ordinal, &reasoning, Some(&text), now()).await?;
    let Some(assistant_entry) = assistant_entry else {
        return Ok(None);
    };
    if let Some(message) = finish_reason.as_ref().and_then(early_end_message) {
        engine.events.emit(SessionEvent::SystemNotice { message });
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
    let boundary_entry = append_entry(engine, EntryKind::TurnBoundary, "{}", now()).await?;
    engine.events.emit(SessionEvent::TurnBoundary {
        ordinal: boundary_entry.ordinal,
    });
    compact_at_boundary(engine, boundary_entry.ordinal, now).await;
    Box::pin(subtask::run_waiting(engine, now)).await?;
    rebuild_memory(engine).await;
    Ok(Some(CompletedTurn {
        user_entries,
        assistant_entry,
        boundary_entry,
    }))
}

fn announce_delivery(engine: &SessionEngine, claimed: &[ClaimedInput]) {
    if claimed.is_empty() {
        return;
    }
    let texts = claimed
        .iter()
        .filter_map(|input| entry_text(&input.entry).ok())
        .collect();
    engine.events.emit(SessionEvent::InputsDelivered { texts });
}

fn early_end_message(reason: &FinishReason) -> Option<String> {
    match reason {
        FinishReason::Length => Some(t!(ANSWER_HIT_OUTPUT_LIMIT).to_string()),
        FinishReason::ContentFilter => Some(t!(ANSWER_STOPPED_BY_PROVIDER).to_string()),
        FinishReason::Stop | FinishReason::ToolCalls | FinishReason::Other(_) => None,
    }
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
        finish_reason,
        ..
    } = response;
    let assistant_entry = persist_assistant_completion(
        engine,
        draft_ordinal,
        &reasoning,
        text.as_deref().filter(|value| !value.is_empty()),
        now(),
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
    if let Some(message) = finish_reason.as_ref().and_then(early_end_message) {
        engine.events.emit(SessionEvent::SystemNotice { message });
    }
    let malformed_call = if finish_reason == Some(FinishReason::Length) {
        t!("tools.call_cut_at_output_limit")
    } else {
        t!("tools.malformed_arguments")
    };
    let Some(next_leaf) =
        execute_tool_batch(engine, tool_calls, &malformed_call, leaf, now).await?
    else {
        return Ok(None);
    };
    leaf = next_leaf;
    let claimed_at_step = engine
        .input_admission
        .claim_pending_inputs(now())
        .await
        .map_err(TurnLoopError::InputAdmission)?;
    announce_delivery(engine, &claimed_at_step);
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
    now: TimestampMs,
) -> Result<Option<MessageEntry>, TurnLoopError> {
    let reasoning_entry = (!reasoning.is_empty())
        .then(|| serde_json::to_string(reasoning))
        .transpose()
        .map_err(|source| TurnLoopError::PayloadEncode { source })?
        .map(|payload| (EntryKind::AssistantReasoning, payload));
    let message_entry = text
        .map(text_payload)
        .transpose()
        .map_err(TurnLoopError::EntryTree)?
        .map(|payload| (EntryKind::AssistantMessage, payload));
    let entries: Vec<(EntryKind, String)> =
        reasoning_entry.into_iter().chain(message_entry).collect();
    let stored = engine
        .entry_tree
        .replace_draft(draft_ordinal, &entries, now)
        .await
        .map_err(TurnLoopError::EntryTree)?;
    for entry in &stored {
        engine.context_cache.push_entry(entry.clone());
    }
    let message = stored
        .into_iter()
        .find(|entry| entry.kind == EntryKind::AssistantMessage);
    if let Some(entry) = &message {
        engine.events.emit(SessionEvent::AssistantMessage {
            ordinal: entry.ordinal,
            text: text.unwrap_or_default().to_owned(),
        });
    }
    Ok(message)
}
