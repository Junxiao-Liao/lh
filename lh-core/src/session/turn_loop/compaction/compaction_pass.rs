use crate::{
    compaction::{
        CompactionError, CompactionSummaryPayload, FallbackContextWindowKey, SummarizeRequest,
        asks_for_ultracode, encode_summary, room_for_input, summarize, summarize_input,
        validate_checkpoint,
    },
    entry_tree::{EntryKind, EntryOrdinal},
    project_state::project_state_paths,
    provider::{Provider, ProviderErrorKind, RetryPatience, estimate_request_tokens},
    request_construction::ContextUsage,
    session_debug_log::{CacheOutcome, DebugEventKind},
    session_events::{RequestKind, SessionEvent},
    store::TimestampMs,
};

use crate::session::turn_loop::{
    compaction_plan::{Trigger, plan_cut, usage_baseline},
    context_entries::{active_context_entries, context_entries, record_context_start},
    engine::SessionEngine,
    error::TurnLoopError,
    request_assembly::assemble_request_from_entries,
};

#[derive(Clone, Debug, PartialEq)]
pub enum CompactionOutcome {
    Compacted { ordinal: EntryOrdinal },
    NothingToCompact,
    Pending,
    Stopped,
    Failed { reason: String },
}

pub(crate) async fn model_window(engine: &SessionEngine) -> (Option<u64>, Option<u64>) {
    let model = engine
        .model
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let without_provider = model.split_once('/').map(|(_, model_id)| model_id);
    let mut entry = None;
    for name in without_provider.into_iter().chain([model.as_str()]) {
        if entry.is_none() {
            entry = engine.provider.find_model(name).await;
        }
    }
    entry.map_or((None, None), |entry| {
        (
            entry.context_window.filter(|window| *window > 0),
            entry.usable_output_limit(),
        )
    })
}

async fn limits_for_compaction(engine: &SessionEngine) -> (Option<u64>, Option<u64>) {
    let (window, output_limit) = model_window(engine).await;
    let fallback = || FallbackContextWindowKey::resolve(&engine.configuration.get());
    (window.or_else(|| Some(fallback())), output_limit)
}

pub(crate) async fn context_usage(engine: &SessionEngine) -> Result<ContextUsage, TurnLoopError> {
    let entries = active_context_entries(engine).await?;
    let tokens = if entries.is_empty() {
        None
    } else {
        Some(resolve_context_tokens(engine, &entries).await?)
    };
    let (window, _) = model_window(engine).await;
    Ok(ContextUsage { tokens, window })
}

async fn resolve_context_tokens(
    engine: &SessionEngine,
    entries: &[crate::entry_tree::MessageEntry],
) -> Result<u64, TurnLoopError> {
    let last_turn = engine
        .usage
        .last_turn()
        .await
        .map_err(TurnLoopError::Session)?
        .and_then(|row| row.usage.zip(row.leaf));
    if let Some(baseline) = usage_baseline(entries, last_turn) {
        return Ok(baseline.total());
    }
    let request = assemble_request_from_entries(engine, entries).await?;
    Ok(estimate_request_tokens(&request))
}

pub(crate) async fn run_pass(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    trigger: Trigger,
    running_since: Option<EntryOrdinal>,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<CompactionOutcome, TurnLoopError> {
    let entries = context_entries(engine, leaf).await?;
    let Some(first_entry) = entries.first() else {
        return Ok(CompactionOutcome::NothingToCompact);
    };
    let limits = limits_for_compaction(engine).await;
    let tokens = resolve_context_tokens(engine, &entries).await?;
    let Some(planned) = plan_cut(&entries, leaf, tokens, limits, &trigger) else {
        return Ok(CompactionOutcome::NothingToCompact);
    };
    let Some((span, kept)) = entries.split_at_checked(planned.keep_index) else {
        return Ok(CompactionOutcome::NothingToCompact);
    };
    let model = engine
        .model
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let call = match summarize_span(engine, &model, limits, span, &trigger, now).await? {
        SummaryStep::Ready(call) => call,
        SummaryStep::Failed(outcome) => return Ok(outcome),
    };
    crate::session::turn_loop::turn_step::record_usage_best_effort(
        engine,
        crate::session::UsageRecord {
            kind: RequestKind::Summary,
            model: &model,
            leaf: None,
            usage: call.usage,
            duration_ms: call.duration_ms,
            now: now(),
        },
    )
    .await;
    let current_leaf = engine
        .entry_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?
        .unwrap_or(leaf);
    let largest_summary = match trigger {
        Trigger::Overflow(_) => None,
        _ => Some(planned.span_tokens),
    };
    if let Err(failure) = validate_checkpoint(&call.text, largest_summary, leaf, current_leaf, kept)
    {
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
        covered_start: first_entry.ordinal.0,
        covered_end: planned.summarize_through.0,
        previous_summary: planned.previous_summary,
        ultracode: running_since.is_some_and(|start| {
            span.iter()
                .any(|entry| entry.ordinal >= start && asks_for_ultracode(entry))
        }),
    };
    let ordinal = commit_summary(engine, &payload, now).await?;
    Ok(CompactionOutcome::Compacted { ordinal })
}

struct SummaryResult {
    text: String,
    usage: Option<crate::provider::Usage>,
    duration_ms: u64,
}

enum SummaryStep {
    Ready(SummaryResult),
    Failed(CompactionOutcome),
}

async fn summarize_span(
    engine: &SessionEngine,
    model: &str,
    (window, output_limit): (Option<u64>, Option<u64>),
    span: &[crate::entry_tree::MessageEntry],
    trigger: &Trigger,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<SummaryStep, TurnLoopError> {
    let input = summarize_input(span, &project_state_paths(&engine.workspace_root));
    let summarize_start = now();
    let call = summarize(
        SummarizeRequest {
            provider: engine.provider.as_ref(),
            model,
            input: &input,
            instructions: match trigger {
                Trigger::Manual(instructions) => instructions.as_deref(),
                _ => None,
            },
            room: window.map(|window| room_for_input(window, output_limit)),
            patience: match trigger {
                Trigger::Overflow(_) => RetryPatience::Overflow,
                _ => RetryPatience::Brief,
            },
            on_pause: &|pause| engine.events.emit(SessionEvent::RequestPaused(pause)),
            cancel: engine.interrupt_signal.token(),
        },
        now,
    )
    .await;
    match call {
        Ok(call) => {
            engine.debug_log.record(
                now(),
                DebugEventKind::ProviderRequested {
                    purpose: "summary".to_owned(),
                    model: model.to_owned(),
                    protocol: call.protocol.clone(),
                    thinking_level: call.thinking_level.clone(),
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
            Ok(SummaryStep::Ready(SummaryResult {
                text: call.text,
                usage: call.usage,
                duration_ms: call.duration_ms,
            }))
        }
        Err(CompactionError::Provider(error)) => {
            let finished = now();
            let duration_ms = finished.0.saturating_sub(summarize_start.0).max(0) as u64;
            let message = error.to_string();
            engine.debug_log.record(
                finished,
                DebugEventKind::ProviderRequested {
                    purpose: "summary".to_owned(),
                    model: model.to_owned(),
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
                finished,
                DebugEventKind::Error {
                    operation: "compaction_summarize".to_owned(),
                    context: Some(model.to_owned()),
                    message: message.clone(),
                },
            );
            Ok(SummaryStep::Failed(match error.kind {
                ProviderErrorKind::Cancelled => CompactionOutcome::Stopped,
                _ => CompactionOutcome::Failed { reason: message },
            }))
        }
        Err(error) => Err(TurnLoopError::Compaction(error)),
    }
}

async fn commit_summary(
    engine: &SessionEngine,
    payload: &CompactionSummaryPayload,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<EntryOrdinal, TurnLoopError> {
    let payload_text =
        encode_summary(payload).map_err(|source| TurnLoopError::PayloadEncode { source })?;
    let summary_entry = engine
        .entry_tree
        .append(EntryKind::CompactionSummary, &payload_text, now())
        .await
        .map_err(TurnLoopError::EntryTree)?;
    record_context_start(engine, summary_entry.ordinal, now()).await?;
    engine.events.emit(SessionEvent::CompactionCompleted {
        ordinal: summary_entry.ordinal,
    });
    Ok(summary_entry.ordinal)
}
