use crate::{
    compaction::{
        CompactionError, CompactionSummaryPayload, SummarizeRequest, encode_summary,
        estimate_entries, summarize, summarize_input, validate_checkpoint,
    },
    entry_tree::{EntryKind, EntryOrdinal},
    project_state::project_state_paths,
    provider::{estimate_request_tokens, estimate_text_tokens},
    request_construction::ContextUsage,
    session_debug_log::{CacheOutcome, DebugEventKind},
    session_events::{RequestKind, SessionEvent},
    store::TimestampMs,
};

use crate::session::turn_loop::{
    compaction_plan::{plan_cut, usage_baseline},
    context::ContextReason,
    engine::SessionEngine,
    error::TurnLoopError,
    request_assembly::{assemble_request_from_entries, chain_entries, open_context_entries},
};

#[derive(Clone, Debug, PartialEq)]
pub enum CompactionOutcome {
    Compacted { ordinal: EntryOrdinal },
    NothingToCompact,
    Pending,
    Failed { reason: String },
}

pub(crate) enum Trigger {
    Auto,
    Manual(Option<String>),
}

pub(crate) async fn model_window(engine: &SessionEngine) -> (Option<u64>, Option<u64>) {
    let model = engine
        .model
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    engine
        .catalog
        .model(&model)
        .await
        .map_or((None, None), |entry| {
            (entry.context_window, entry.output_limit)
        })
}

pub(crate) async fn context_usage(engine: &SessionEngine) -> Result<ContextUsage, TurnLoopError> {
    let entries = open_context_entries(engine).await?;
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
    let plan = engine
        .plan
        .entries()
        .await
        .map_err(TurnLoopError::SessionPlan)?;
    let request = assemble_request_from_entries(engine, entries, &plan).await?;
    Ok(estimate_request_tokens(&request))
}

pub(crate) async fn run_pass(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    start: EntryOrdinal,
    trigger: Trigger,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<CompactionOutcome, TurnLoopError> {
    let is_auto = matches!(trigger, Trigger::Auto);
    let instructions = match trigger {
        Trigger::Auto => None,
        Trigger::Manual(instructions) => instructions,
    };
    let entries = chain_entries(engine, leaf, start).await?;
    let Some(first_entry) = entries.first() else {
        return Ok(CompactionOutcome::NothingToCompact);
    };
    let (window, output_limit) = model_window(engine).await;
    let tokens = resolve_context_tokens(engine, &entries).await?;
    let Some(planned) = plan_cut(&entries, tokens, window, output_limit, is_auto) else {
        return Ok(CompactionOutcome::NothingToCompact);
    };
    let Some((span, kept)) = entries.split_at_checked(planned.keep_index) else {
        return Ok(CompactionOutcome::NothingToCompact);
    };
    let model = engine
        .model
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let call = match summarize_span(engine, &model, span, instructions.as_deref(), now).await? {
        SummaryStep::Ready(call) => call,
        SummaryStep::Failed(outcome) => return Ok(outcome),
    };
    crate::session::turn_loop::turn_step::record_usage_best_effort(
        engine,
        crate::session::turn_loop::turn_step::UsageRecordInput {
            usage_store: &engine.usage,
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
        covered_start: first_entry.ordinal.0,
        covered_end: planned.summarize_through.0,
        previous_summary: planned.previous_summary,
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
    span: &[crate::entry_tree::MessageEntry],
    instructions: Option<&str>,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<SummaryStep, TurnLoopError> {
    let input = summarize_input(span, &project_state_paths(&engine.workspace_root));
    let summarize_start = now();
    let call = summarize(
        SummarizeRequest {
            provider: engine.provider.as_ref(),
            model,
            thinking: engine.thinking_value(),
            input: &input,
            instructions,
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
            Ok(SummaryStep::Failed(CompactionOutcome::Failed {
                reason: message,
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
    engine.context_cache.invalidate_branch();
    engine.events.emit(SessionEvent::CompactionCompleted {
        ordinal: summary_entry.ordinal,
    });
    Ok(summary_entry.ordinal)
}
