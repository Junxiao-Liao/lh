//! The compaction pass at a completed interaction boundary: budget check,
//! pair-balanced cut, auxiliary summary call, checkpoint validation and the
//! durable context bracket. A rejected or failed pass keeps the prior view.

use crate::{
    compaction::{
        CompactionSummaryPayload, CompactionError, encode_summary, estimate_entries,
        reported_context_tokens, select_cut, should_compact, summarize, summarize_input,
        tail_budget, validate_checkpoint,
    },
    entry_tree::{EntryKind, EntryOrdinal, EntryTreeError},
    provider::{estimate_request_tokens, estimate_text_tokens},
    session_debug_log::{CacheOutcome, DebugEventKind},
    session_events::{RequestKind, SessionEvent},
    store::TimestampMs,
};

use super::{
    context::ContextReason,
    engine::SessionEngine,
    error::TurnLoopError,
    runner::{assemble_request, chain_entries},
};

#[derive(Clone, Debug, PartialEq)]
pub enum CompactionOutcome {
    Compacted { ordinal: EntryOrdinal },
    NothingToCompact,
    Pending,
    Failed { reason: String },
}

pub enum Trigger {
    Auto,
    Manual(Option<String>),
}

/// The active model's window and output limit from the cached catalog; an
/// unknown model or absent catalog leaves both unavailable.
pub async fn model_window(engine: &SessionEngine) -> (Option<u64>, Option<u64>) {
    let model = engine
        .model
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let Some((provider_id, entry_id)) = model.split_once('/') else {
        return (None, None);
    };
    let Ok(Some(cached)) = engine.catalog.read(provider_id).await else {
        return (None, None);
    };
    match cached.entries.iter().find(|entry| entry.id == entry_id) {
        Some(entry) => (entry.context_window, entry.output_limit),
        None => (None, None),
    }
}

/// The context size the watermark reads: the last turn's reported usage plus
/// the estimated trailing change, or a full local estimate when no valid
/// baseline exists. Usage recorded before a compaction is never trusted.
pub async fn context_tokens(
    engine: &SessionEngine,
    entries: &[crate::entry_tree::MessageEntry],
    request: &crate::provider::ModelRequest,
) -> Result<u64, TurnLoopError> {
    let last_summary = entries
        .iter()
        .rev()
        .find(|entry| entry.kind == EntryKind::CompactionSummary)
        .map(|entry| entry.ordinal);
    if let Some(row) = engine
        .usage
        .last_turn()
        .await
        .map_err(TurnLoopError::Session)?
        && let (Some(usage), Some(leaf)) = (row.usage, row.leaf)
        && last_summary.is_none_or(|summary| leaf >= summary)
        && let Some(position) = entries.iter().position(|entry| entry.ordinal == leaf)
    {
        let trailing = estimate_entries(&entries[position + 1..]);
        return Ok(reported_context_tokens(usage) + trailing);
    }
    Ok(estimate_request_tokens(request))
}

pub async fn run_pass(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    start: EntryOrdinal,
    trigger: Trigger,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<CompactionOutcome, TurnLoopError> {
    let instructions = match &trigger {
        Trigger::Auto => None,
        Trigger::Manual(instructions) => instructions.clone(),
    };
    let entries = chain_entries(&engine.entry_tree, leaf, start).await?;
    if entries.is_empty() {
        return Ok(CompactionOutcome::NothingToCompact);
    }
    let plan = engine
        .plan
        .entries()
        .await
        .map_err(TurnLoopError::SessionPlan)?;
    let request = assemble_request(engine, leaf, start, &plan).await?;
    let (window, output_limit) = model_window(engine).await;
    let tokens = context_tokens(engine, &entries, &request).await?;
    if matches!(trigger, Trigger::Auto) && !should_compact(tokens, window, output_limit) {
        return Ok(CompactionOutcome::NothingToCompact);
    }
    // A manual pass keeps at most half the conversation, so an explicit
    // /compact bounds the view even far below the automatic watermark.
    let budget = match trigger {
        Trigger::Auto => tail_budget(window.unwrap_or(tokens)),
        Trigger::Manual(_) => {
            tail_budget(window.unwrap_or(tokens)).min(estimate_entries(&entries) / 2)
        }
    };
    let Some(cut) = select_cut(&entries, budget) else {
        return Ok(CompactionOutcome::NothingToCompact);
    };
    let keep_index = entries
        .iter()
        .position(|entry| entry.ordinal == cut.keep_from)
        .ok_or(TurnLoopError::EntryTree(
            EntryTreeError::InvalidTranscript {
                ordinal: cut.keep_from,
            },
        ))?;
    let span = &entries[..keep_index];
    let kept = &entries[keep_index..];
    let previous_summary = span
        .iter()
        .rev()
        .find(|entry| entry.kind == EntryKind::CompactionSummary)
        .map(|entry| entry.ordinal.0);
    let model = engine
        .model
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let input = summarize_input(span);
    let summarize_start = now();
    let call = summarize(
        engine.provider.as_ref(),
        &model,
        engine.thinking,
        &input,
        instructions.as_deref(),
        std::sync::Arc::clone(&engine.interrupt_state),
        now,
    )
    .await;
    let call = match call {
        Ok(call) => {
            engine.debug_log.record(
                now(),
                DebugEventKind::ProviderRequested {
                    purpose: "summary".to_owned(),
                    model: model.clone(),
                    duration_ms: call.duration_ms,
                    outcome: "completed".to_owned(),
                    uncached_input_tokens: call.usage.map(|u| u.uncached_input),
                    cache_read_tokens: call.usage.map(|u| u.cache_read),
                    cache_write_tokens: call.usage.map(|u| u.cache_write),
                    output_tokens: call.usage.map(|u| u.output),
                    reasoning_tokens: call.usage.and_then(|u| u.reasoning),
                    cache_outcome: CacheOutcome::from_counts(
                        call.usage.is_some(),
                        call.usage.map(|u| u.cache_read),
                    ),
                    error_kind: None,
                },
            );
            call
        }
        Err(CompactionError::Provider(error)) => {
            let finished = now();
            let duration_ms = finished.0.saturating_sub(summarize_start.0).max(0) as u64;
            let message = error.to_string();
            engine.debug_log.record(
                finished,
                DebugEventKind::ProviderRequested {
                    purpose: "summary".to_owned(),
                    model: model.clone(),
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
                finished,
                DebugEventKind::Error {
                    operation: "compaction_summarize".to_owned(),
                    context: Some(model),
                    message: message.clone(),
                },
            );
            return Ok(CompactionOutcome::Failed { reason: message });
        }
        Err(error) => return Err(TurnLoopError::Compaction(error)),
    };
    engine
        .usage
        .record(
            RequestKind::Summary,
            &model,
            None,
            call.usage,
            call.duration_ms,
            now(),
        )
        .await
        .map_err(TurnLoopError::Session)?;
    engine.events.emit(SessionEvent::RequestCompleted {
        kind: RequestKind::Summary,
        usage: call.usage,
        duration_ms: call.duration_ms,
    });
    let current_leaf = engine
        .entry_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?
        .unwrap_or(leaf);
    let span_tokens = estimate_entries(span);
    if let Err(failure) = validate_checkpoint(
        &call.text,
        estimate_text_tokens(&call.text),
        span_tokens,
        leaf,
        current_leaf,
        kept,
    ) {
        let reason = CompactionError::Checkpoint(failure).to_string();
        engine.debug_log.record(
            now(),
            DebugEventKind::Error {
                operation: "compaction_checkpoint".to_owned(),
                context: Some(format!("leaf={} current_leaf={}", leaf.0, current_leaf.0)),
                message: reason.clone(),
            },
        );
        return Ok(CompactionOutcome::Failed { reason });
    }
    let payload = CompactionSummaryPayload {
        summary: call.text,
        covered_start: entries[0].ordinal.0,
        covered_end: cut.summarize_through.0,
        previous_summary,
    };
    let payload_text =
        encode_summary(&payload).map_err(|source| TurnLoopError::PayloadEncode { source })?;
    let summary_entry = engine
        .entry_tree
        .append(EntryKind::CompactionSummary, &payload_text, now())
        .await
        .map_err(TurnLoopError::EntryTree)?;
    if let Some(open) = engine
        .live_contexts
        .open_live_context()
        .await
        .map_err(TurnLoopError::LiveContext)?
    {
        engine
            .live_contexts
            .complete(open.sequence, now())
            .await
            .map_err(TurnLoopError::LiveContext)?;
    }
    engine
        .live_contexts
        .start(summary_entry.ordinal, ContextReason::Compaction, now())
        .await
        .map_err(TurnLoopError::LiveContext)?;
    engine.events.emit(SessionEvent::CompactionCompleted {
        ordinal: summary_entry.ordinal,
    });
    Ok(CompactionOutcome::Compacted {
        ordinal: summary_entry.ordinal,
    })
}