//! The side-request mechanics: a display-only question over a copy of the
//! current request view. It streams through the provider, records auxiliary
//! usage and never touches the entry tree, the plan or pending input.

use std::sync::{
    Arc, Mutex,
    atomic::AtomicBool,
};

use rust_i18n::t;
use tokio::sync::mpsc::{self, UnboundedSender};

use crate::{
    entry_tree::EntryOrdinal,
    provider::{ModelMessage, ModelStreamEvent, ProviderErrorKind, Usage},
    session_events::RequestKind,
    store::TimestampMs,
};

use super::{
    engine::SessionEngine,
    error::TurnLoopError,
    runner::assemble_request,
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
    cancel: Arc<AtomicBool>,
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
            thinking: engine.thinking,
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
        .complete_stream(&request, inner_tx, Arc::clone(&cancel))
        .await;
    let duration_ms = now().0.saturating_sub(start.0).max(0) as u64;
    let _ = forwarder.await;
    let streamed = *last_usage
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (outcome, usage) = match result {
        Ok(response) => (
            Ok(SideAnswer {
                text: response.text,
                usage: response.usage.or(streamed),
                duration_ms,
                cancelled: false,
            }),
            response.usage.or(streamed),
        ),
        Err(error) if error.kind == ProviderErrorKind::Cancelled => (
            Ok(SideAnswer {
                text: None,
                usage: streamed,
                duration_ms,
                cancelled: true,
            }),
            streamed,
        ),
        Err(error) => (Err(TurnLoopError::Provider(error)), streamed),
    };
    engine
        .usage
        .record(RequestKind::Side, &model, None, usage, duration_ms, now())
        .await
        .map_err(TurnLoopError::Session)?;
    outcome
}