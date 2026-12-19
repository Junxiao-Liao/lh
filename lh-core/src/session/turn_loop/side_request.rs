use std::sync::{Arc, Mutex};

use rust_i18n::t;
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio_util::sync::CancellationToken;

use crate::{
    entry_tree::EntryOrdinal,
    provider::{ModelMessage, ModelStreamEvent, Provider, ProviderErrorKind, Usage},
    session_debug_log::{CacheOutcome, DebugEventKind},
    session_events::RequestKind,
    store::TimestampMs,
};

use super::{
    engine::SessionEngine, error::TurnLoopError, request_assembly::assemble_request,
    strings::SIDE_QUESTION,
};

#[derive(Clone, Debug, PartialEq)]
pub struct SideAnswer {
    pub text: Option<String>,
    pub usage: Option<Usage>,
    pub duration_ms: u64,
    pub cancelled: bool,
}

pub async fn run(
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
    let plan = engine
        .plan
        .entries()
        .await
        .map_err(TurnLoopError::SessionPlan)?;
    let mut request = match leaf {
        Some(leaf) => {
            let start = engine
                .live_contexts
                .open_live_context()
                .await
                .map_err(TurnLoopError::LiveContext)?
                .map(|open| open.start_entry)
                .unwrap_or(EntryOrdinal(0));
            assemble_request(engine, leaf, start, &plan).await?
        }
        None => crate::provider::ModelRequest {
            model: engine
                .model
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
            thinking: engine.thinking_value(),
            system: if plan.is_empty() {
                Vec::new()
            } else {
                vec![crate::request_construction::render_plan_section(&plan)]
            },
            ..Default::default()
        },
    };
    request.tools = Vec::new();
    request.messages.push(ModelMessage::User {
        text: t!(SIDE_QUESTION, question = question).to_string(),
    });
    let model = request.model.clone();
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
    let (outcome, usage, protocol, thinking_level, log_outcome, error_kind, error_message) =
        match result {
            Ok(response) => {
                let final_usage = response.usage.or(streamed);
                (
                    Ok(SideAnswer {
                        text: response.text,
                        usage: final_usage,
                        duration_ms,
                        cancelled: false,
                    }),
                    final_usage,
                    response.protocol,
                    response.thinking_level,
                    "completed",
                    None,
                    None,
                )
            }
            Err(error) if error.kind == ProviderErrorKind::Cancelled => (
                Ok(SideAnswer {
                    text: None,
                    usage: streamed,
                    duration_ms,
                    cancelled: true,
                }),
                streamed,
                error.protocol,
                error.thinking_level,
                "cancelled",
                Some("cancelled".to_owned()),
                None,
            ),
            Err(error) => {
                let kind = Some(format!("{:?}", error.kind).to_lowercase());
                let protocol = error.protocol.clone();
                let thinking_level = error.thinking_level.clone();
                let message = error.to_string();
                (
                    Err(TurnLoopError::Provider(error)),
                    streamed,
                    protocol,
                    thinking_level,
                    "failed",
                    kind,
                    Some(message),
                )
            }
        };
    let recorded_at = now();
    engine.debug_log.record(
        recorded_at,
        DebugEventKind::ProviderRequested {
            purpose: "side".to_owned(),
            model: model.clone(),
            protocol,
            thinking_level,
            duration_ms,
            outcome: log_outcome.to_owned(),
            uncached_input_tokens: usage.map(|u| u.uncached_input),
            cache_read_tokens: usage.map(|u| u.cache_read),
            cache_write_tokens: usage.map(|u| u.cache_write),
            output_tokens: usage.map(|u| u.output),
            reasoning_tokens: usage.and_then(|u| u.reasoning),
            cache_outcome: CacheOutcome::from_counts(usage.is_some(), usage.map(|u| u.cache_read)),
            error_kind,
        },
    );
    if let Some(message) = error_message {
        engine.debug_log.record(
            recorded_at,
            DebugEventKind::Error {
                operation: "provider_side".to_owned(),
                context: Some(model.clone()),
                message,
            },
        );
    }
    engine
        .usage
        .record(
            RequestKind::Side,
            &model,
            None,
            usage,
            duration_ms,
            recorded_at,
        )
        .await
        .map_err(TurnLoopError::Session)?;
    outcome
}
