use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::sync::mpsc::{self, UnboundedSender};
use tokio_util::sync::CancellationToken;

use crate::{
    entry_tree::EntryOrdinal,
    prompts::{prompt_text, render_template},
    provider::{
        ModelMessage, ModelRequestRecord, ModelResponse, ModelStreamEvent, Provider, ProviderError,
        ProviderErrorKind, RetryPatience, ToolUse, Usage,
    },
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
        .unwrap_or_else(std::sync::PoisonError::into_inner);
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
    request.patience = RetryPatience::Brief;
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
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(usage);
            }
            let _ = events.send(event);
        }
    });
    (inner_tx, last_usage, forwarder)
}

async fn finish_side_request(
    engine: &SessionEngine,
    model: &str,
    duration_ms: u64,
    result: Result<ModelResponse, ProviderError>,
    streamed: Option<Usage>,
    recorded_at: TimestampMs,
) -> Result<SideAnswer, TurnLoopError> {
    let record = ModelRequestRecord {
        purpose: "side",
        model,
        session_id: &engine.session_id,
        duration: Duration::from_millis(duration_ms),
    };
    match &result {
        Ok(_) => record.succeeded(),
        Err(error) => record.failed(error),
    }
    let usage = result
        .as_ref()
        .ok()
        .and_then(|response| response.usage)
        .or(streamed);
    crate::session::turn_loop::turn_step::record_usage_best_effort(
        engine,
        crate::session::UsageRecord {
            kind: RequestKind::Side,
            model,
            leaf: None,
            usage,
            duration_ms,
            now: recorded_at,
        },
    )
    .await;
    match result {
        Ok(response) => Ok(SideAnswer {
            text: response.text,
            usage,
            duration_ms,
            cancelled: false,
        }),
        Err(error) if error.kind == ProviderErrorKind::Cancelled => Ok(SideAnswer {
            text: None,
            usage,
            duration_ms,
            cancelled: true,
        }),
        Err(error) => Err(TurnLoopError::Provider(error)),
    }
}
