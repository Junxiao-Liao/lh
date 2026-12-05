use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use crate::{
    provider::{ModelMessage, ModelRequest, Provider, ProviderErrorKind},
    session_events::EventSink,
    store::TimestampMs,
};

use super::{
    budget::charge_tokens,
    error::ResearchError,
    runner::ResearchUsageRecorder,
    telemetry::emit_and_record_usage,
};

const MAX_JSON_RETRIES: usize = 2;

pub(super) struct JsonCallResult<T> {
    pub parsed: T,
    pub raw_text: String,
    pub tokens_spent: u64,
    pub tokens_estimated: bool,
}

pub(super) async fn complete_json_with_retry<T, F>(
    provider: &dyn Provider,
    mut request: ModelRequest,
    events: &Arc<dyn EventSink>,
    usage_recorder: Option<&Arc<dyn ResearchUsageRecorder>>,
    interrupt: &Arc<AtomicBool>,
    now: TimestampMs,
    parse: F,
) -> Result<JsonCallResult<T>, ResearchError>
where
    F: Fn(&str) -> Result<T, ResearchError>,
{
    let mut total_tokens_spent = 0u64;
    let mut any_estimated = false;
    for attempt in 0..=MAX_JSON_RETRIES {
        if interrupt.load(Ordering::Relaxed) {
            return Err(ResearchError::Interrupted);
        }
        let cancel_token = tokio_util::sync::CancellationToken::new();
        let watcher_flag = Arc::clone(interrupt);
        let watcher_token = cancel_token.clone();
        let watcher = tokio::spawn(async move {
            loop {
                if watcher_flag.load(Ordering::Relaxed) {
                    watcher_token.cancel();
                    break;
                }
                tokio::select! {
                    _ = watcher_token.cancelled() => break,
                    _ = tokio::time::sleep(std::time::Duration::from_millis(50)) => {}
                }
            }
        });
        let started = std::time::Instant::now();
        let response = provider
            .complete_cancellable(&request, cancel_token.clone())
            .await;
        cancel_token.cancel();
        let _ = watcher.await;
        let response = match response {
            Ok(response) => response,
            Err(error) if error.kind == ProviderErrorKind::Cancelled => {
                return Err(ResearchError::Interrupted);
            }
            Err(error) => return Err(ResearchError::from(error)),
        };
        let duration_ms = started.elapsed().as_millis() as u64;
        emit_and_record_usage(
            events,
            usage_recorder,
            &request.model,
            response.usage,
            duration_ms,
            now,
        )
        .await;
        let raw_text = response.text.as_deref().unwrap_or_default().to_owned();
        let (tokens_spent, tokens_estimated) =
            charge_tokens(&request, response.text.as_deref(), response.usage);
        total_tokens_spent = total_tokens_spent.saturating_add(tokens_spent);
        any_estimated |= tokens_estimated;
        match parse(&raw_text) {
            Ok(parsed) => {
                return Ok(JsonCallResult {
                    parsed,
                    raw_text,
                    tokens_spent: total_tokens_spent,
                    tokens_estimated: any_estimated,
                });
            }
            Err(ResearchError::ModelResponse { stage, detail }) if attempt < MAX_JSON_RETRIES => {
                request.messages.push(ModelMessage::Assistant {
                    text: raw_text,
                });
                request.messages.push(ModelMessage::User {
                    text: format!(
                        "Your previous {stage} response was not valid JSON matching the required schema ({detail}). Reply with one valid JSON object only and no extra prose."
                    ),
                });
            }
            Err(error) => return Err(error),
        }
    }
    Err(ResearchError::ModelResponse {
        stage: "json_retry".to_owned(),
        detail: "exhausted JSON format retries".to_owned(),
    })
}
