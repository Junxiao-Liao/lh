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

use super::draft::{DraftState, SHORTEST_SAVE_INTERVAL};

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
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<Option<StepResponse>, TurnLoopError> {
    match request_model_step(engine, leaf, now).await {
        Err(TurnLoopError::Provider(error))
            if error.kind == ProviderErrorKind::RejectedReasoning =>
        {
            engine.context_cache.reject_reasoning_until(Some(leaf));
            request_model_step(engine, leaf, now).await
        }
        outcome => outcome,
    }
}

async fn request_model_step(
    engine: &SessionEngine,
    leaf: EntryOrdinal,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<Option<StepResponse>, TurnLoopError> {
    let request = assemble_request(engine, leaf).await?;
    let request_start = now();
    let (stream_tx, relay) = spawn_stream_relay(engine);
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
            log_provider_completed(engine, &request.model, &response, duration_ms, now());
            response
        }
        StreamOutcome::Cancelled => {
            save_interrupted_draft(engine, &mut draft, now()).await;
            return Ok(None);
        }
        StreamOutcome::Completed(Err(error)) if error.kind == ProviderErrorKind::Cancelled => {
            save_interrupted_draft(engine, &mut draft, now()).await;
            return Ok(None);
        }
        StreamOutcome::Completed(Err(error)) => {
            save_interrupted_draft(engine, &mut draft, now()).await;
            log_provider_failed(engine, &request.model, &error, duration_ms, now());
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

fn spawn_stream_relay(
    engine: &SessionEngine,
) -> (
    tokio::sync::mpsc::UnboundedSender<ModelStreamEvent>,
    tokio::task::JoinHandle<DraftState>,
) {
    let (stream_tx, mut stream_rx) = tokio::sync::mpsc::unbounded_channel();
    let sink = Arc::clone(&engine.events);
    let checkpoint_tree = engine.entry_tree.clone();
    let relay = tokio::spawn(async move {
        let mut draft = DraftState::new();
        let mut ticker = tokio::time::interval(SHORTEST_SAVE_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        ticker.tick().await;
        loop {
            tokio::select! {
                biased;
                event = stream_rx.recv() => match event {
                    Some(ModelStreamEvent::TextDelta(delta)) => {
                        draft.text.push_str(&delta);
                        sink.emit(SessionEvent::AssistantTextDelta { delta });
                        draft.save_when_due(&checkpoint_tree).await;
                    }
                    Some(ModelStreamEvent::ThinkingDelta(delta)) => {
                        draft.thinking.push_str(&delta);
                        sink.emit(SessionEvent::AssistantThinkingDelta { delta });
                        draft.save_when_due(&checkpoint_tree).await;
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
                    Some(ModelStreamEvent::AnswerRestarted) => {
                        draft.restart();
                        sink.emit(SessionEvent::AssistantAnswerRestarted);
                    }
                    Some(ModelStreamEvent::RequestPaused(pause)) => {
                        sink.emit(SessionEvent::RequestPaused(pause));
                    }
                    Some(ModelStreamEvent::Notice(message)) => {
                        sink.emit(SessionEvent::SystemNotice { message });
                    }
                    Some(ModelStreamEvent::Usage(_)) => {}
                    None => break,
                },
                _ = ticker.tick() => {
                    draft.save_when_due(&checkpoint_tree).await;
                }
            }
        }
        draft
    });
    (stream_tx, relay)
}

async fn save_interrupted_draft(engine: &SessionEngine, draft: &mut DraftState, now: TimestampMs) {
    draft.save(&engine.entry_tree, now).await;
    if draft.ordinal.is_some() {
        engine.context_cache.forget_entries();
    }
}

fn log_provider_completed(
    engine: &SessionEngine,
    model: &str,
    response: &ModelResponse,
    duration_ms: u64,
    now: TimestampMs,
) {
    let usage = response.usage;
    engine.debug_log.record(
        now,
        DebugEventKind::ProviderRequested {
            purpose: "turn".to_owned(),
            model: model.to_owned(),
            protocol: response.protocol.clone(),
            thinking_level: response.thinking_level.clone(),
            duration_ms,
            outcome: "completed".to_owned(),
            uncached_input_tokens: usage.map(|u| u.uncached_input),
            cache_read_tokens: usage.map(|u| u.cache_read),
            cache_write_tokens: usage.map(|u| u.cache_write),
            output_tokens: usage.map(|u| u.output),
            reasoning_tokens: usage.and_then(|u| u.reasoning),
            cache_outcome: CacheOutcome::from_counts(usage.is_some(), usage.map(|u| u.cache_read)),
            error_kind: None,
        },
    );
}

fn log_provider_failed(
    engine: &SessionEngine,
    model: &str,
    error: &ProviderError,
    duration_ms: u64,
    now: TimestampMs,
) {
    engine.debug_log.record(
        now,
        DebugEventKind::ProviderRequested {
            purpose: "turn".to_owned(),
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
        now,
        DebugEventKind::Error {
            operation: "provider_turn".to_owned(),
            context: Some(model.to_owned()),
            message: error.to_string(),
        },
    );
}
