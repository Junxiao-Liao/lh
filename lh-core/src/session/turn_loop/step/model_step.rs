use std::{sync::Arc, time::Duration};

use tokio::time::MissedTickBehavior;

use crate::{
    entry_tree::EntryOrdinal,
    provider::{ModelResponse, ModelStreamEvent, Provider, ProviderError, ProviderErrorKind},
    session::turn_loop::{
        engine::SessionEngine, error::TurnLoopError, request_assembly::assemble_request,
    },
    session_debug_log::{CacheOutcome, DebugEventKind},
    session_events::SessionEvent,
    store::TimestampMs,
};

use super::draft::{DraftState, PARTIAL_FLUSH_BYTES, PARTIAL_FLUSH_INTERVAL};

const STREAM_CANCEL_GRACE: Duration = Duration::from_millis(500);

pub(super) struct StepResponse {
    pub(super) response: ModelResponse,
    pub(super) draft_ordinal: Option<EntryOrdinal>,
    pub(super) request_model: String,
    pub(super) request_leaf: EntryOrdinal,
    pub(super) duration_ms: u64,
}

enum StreamOutcome {
    Completed(Result<ModelResponse, ProviderError>),
    Cancelled,
}

pub(super) async fn execute_model_step(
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

