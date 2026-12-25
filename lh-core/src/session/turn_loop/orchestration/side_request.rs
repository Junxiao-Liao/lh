use std::sync::{Arc, Mutex};

use tokio::sync::mpsc::{self, UnboundedSender};
use tokio_util::sync::CancellationToken;

use crate::{
    entry_tree::EntryOrdinal,
    prompts::{prompt_text, render_template},
    provider::{ModelMessage, ModelStreamEvent, Provider, ProviderErrorKind, ToolUse, Usage},
    session_debug_log::{CacheOutcome, DebugEventKind},
    session_events::RequestKind,
    store::TimestampMs,
};

use crate::session::turn_loop::{
    engine::SessionEngine,
    error::TurnLoopError,
    request_assembly::{assemble_request, assemble_request_from_entries},
};

const SIDE_QUESTION: &str = include_str!("../../../../prompts/sections/side_question.md");

#[derive(Clone, Debug, PartialEq)]
pub struct SideAnswer {
    pub text: Option<String>,
    pub usage: Option<Usage>,
    pub duration_ms: u64,
    pub cancelled: bool,
}

pub(crate) async fn run(
    engine: &SessionEngine,
    question: &str,
    events: UnboundedSender<ModelStreamEvent>,
    cancel: CancellationToken,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<SideAnswer, TurnLoopError> {
    let leaf = engine
        .entry_tree
        .active_leaf()
        .await
        .map_err(TurnLoopError::EntryTree)?;
    match ask(engine, leaf, question, events.clone(), cancel.clone(), now).await {
        Err(TurnLoopError::Provider(error))
            if error.kind == ProviderErrorKind::RejectedReasoning =>
        {
            engine.context_cache.reject_reasoning_until(leaf);
            ask(engine, leaf, question, events, cancel, now).await
        }
        outcome => outcome,
    }
}

async fn ask(
    engine: &SessionEngine,
    leaf: Option<EntryOrdinal>,
    question: &str,
    events: UnboundedSender<ModelStreamEvent>,
    cancel: CancellationToken,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<SideAnswer, TurnLoopError> {
    let request = prepare_side_request(engine, leaf, question).await?;
    let model = request.model.clone();
    let (inner_tx, last_usage, forwarder) = spawn_usage_forwarder(events);
    let start = now();
    let result = engine
        .provider
        .complete_stream(&request, inner_tx, cancel)
        .await;
    let duration_ms = now().0.saturating_sub(start.0).max(0) as u64;
    let _ = forwarder.await;
    let streamed = *last_usage
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    finish_side_request(engine, &model, duration_ms, result, streamed, now()).await
}

async fn prepare_side_request(
    engine: &SessionEngine,
    leaf: Option<EntryOrdinal>,
    question: &str,
) -> Result<crate::provider::ModelRequest, TurnLoopError> {
    let mut request = match leaf {
        Some(leaf) => assemble_request(engine, leaf).await?,
        None => assemble_request_from_entries(engine, &[]).await?,
    };
    request.tool_use = ToolUse::Forbidden;
    request.messages.push(ModelMessage::User {
        text: render_template(prompt_text(SIDE_QUESTION), &[("question", question)]),
    });
    Ok(request)
}

fn spawn_usage_forwarder(
    events: UnboundedSender<ModelStreamEvent>,
) -> (
    UnboundedSender<ModelStreamEvent>,
    Arc<Mutex<Option<Usage>>>,
    tokio::task::JoinHandle<()>,
) {
    let last_usage: Arc<Mutex<Option<Usage>>> = Arc::new(Mutex::new(None));
    let (inner_tx, mut inner_rx) = mpsc::unbounded_channel();
    let forward_usage = Arc::clone(&last_usage);
    let forwarder = tokio::spawn(async move {
        while let Some(event) = inner_rx.recv().await {
            if let ModelStreamEvent::Usage(usage) = event {
                *forward_usage
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(usage);
            }
            let _ = events.send(event);
        }
    });
    (inner_tx, last_usage, forwarder)
}

struct SideTelemetry {
    usage: Option<Usage>,
    protocol: Option<String>,
    thinking_level: Option<String>,
    log_outcome: &'static str,
    error_kind: Option<String>,
    error_message: Option<String>,
}

async fn finish_side_request(
    engine: &SessionEngine,
    model: &str,
    duration_ms: u64,
    result: Result<crate::provider::ModelResponse, crate::provider::ProviderError>,
    streamed: Option<Usage>,
    recorded_at: TimestampMs,
) -> Result<SideAnswer, TurnLoopError> {
    let (outcome, telemetry) = classify_side_result(result, streamed, duration_ms);
    log_side_telemetry(engine, model, duration_ms, telemetry, recorded_at).await;
    outcome
}

fn classify_side_result(
    result: Result<crate::provider::ModelResponse, crate::provider::ProviderError>,
    streamed: Option<Usage>,
    duration_ms: u64,
) -> (Result<SideAnswer, TurnLoopError>, SideTelemetry) {
    match result {
        Ok(response) => {
            let usage = response.usage.or(streamed);
            (
                Ok(SideAnswer {
                    text: response.text,
                    usage,
                    duration_ms,
                    cancelled: false,
                }),
                SideTelemetry {
                    usage,
                    protocol: response.protocol,
                    thinking_level: response.thinking_level,
                    log_outcome: "completed",
                    error_kind: None,
                    error_message: None,
                },
            )
        }
        Err(error) if error.kind == ProviderErrorKind::Cancelled => (
            Ok(SideAnswer {
                text: None,
                usage: streamed,
                duration_ms,
                cancelled: true,
            }),
            SideTelemetry {
                usage: streamed,
                protocol: error.protocol,
                thinking_level: error.thinking_level,
                log_outcome: "cancelled",
                error_kind: Some("cancelled".to_owned()),
                error_message: None,
            },
        ),
        Err(error) => {
            let error_kind = Some(format!("{:?}", error.kind).to_lowercase());
            let protocol = error.protocol.clone();
            let thinking_level = error.thinking_level.clone();
            let message = error.to_string();
            (
                Err(TurnLoopError::Provider(error)),
                SideTelemetry {
                    usage: streamed,
                    protocol,
                    thinking_level,
                    log_outcome: "failed",
                    error_kind,
                    error_message: Some(message),
                },
            )
        }
    }
}

async fn log_side_telemetry(
    engine: &SessionEngine,
    model: &str,
    duration_ms: u64,
    telemetry: SideTelemetry,
    recorded_at: TimestampMs,
) {
    let usage = telemetry.usage;
    engine.debug_log.record(
        recorded_at,
        DebugEventKind::ProviderRequested {
            purpose: "side".to_owned(),
            model: model.to_owned(),
            protocol: telemetry.protocol,
            thinking_level: telemetry.thinking_level,
            duration_ms,
            outcome: telemetry.log_outcome.to_owned(),
            uncached_input_tokens: usage.map(|u| u.uncached_input),
            cache_read_tokens: usage.map(|u| u.cache_read),
            cache_write_tokens: usage.map(|u| u.cache_write),
            output_tokens: usage.map(|u| u.output),
            reasoning_tokens: usage.and_then(|u| u.reasoning),
            cache_outcome: CacheOutcome::from_counts(usage.is_some(), usage.map(|u| u.cache_read)),
            error_kind: telemetry.error_kind,
        },
    );
    if let Some(message) = telemetry.error_message {
        engine.debug_log.record(
            recorded_at,
            DebugEventKind::Error {
                operation: "provider_side".to_owned(),
                context: Some(model.to_owned()),
                message,
            },
        );
    }
    crate::session::turn_loop::turn_step::record_usage_best_effort(
        engine,
        crate::session::turn_loop::turn_step::UsageRecordInput {
            usage_store: &engine.usage,
            kind: RequestKind::Side,
            model,
            leaf: None,
            usage,
            duration_ms,
            now: recorded_at,
            emit_completed: false,
        },
    )
    .await;
}
