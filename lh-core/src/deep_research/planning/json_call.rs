use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use tokio_util::sync::CancellationToken;

use crate::{
    prompts::{prompt_text, render_template},
    provider::{ModelMessage, ModelRequest, Provider, ProviderErrorKind},
    session_events::EventSink,
    store::TimestampMs,
};

use crate::deep_research::{
    budget::charge_tokens, error::DeepResearchError, runner::DeepResearchUsageRecorder,
    telemetry::emit_and_record_usage,
};

const MAX_JSON_RETRIES: usize = 2;
const JSON_RETRY_PROMPT: &str = include_str!("../../../prompts/structured_output/json_retry.md");

pub(in crate::deep_research) struct JsonCallResult<T> {
    pub parsed: T,
    pub raw_text: String,
    pub tokens_spent: u64,
    pub tokens_estimated: bool,
}

pub(in crate::deep_research) struct JsonCallContext<'a> {
    pub provider: &'a dyn Provider,
    pub events: &'a Arc<dyn EventSink>,
    pub usage_recorder: Option<&'a Arc<dyn DeepResearchUsageRecorder>>,
    pub interrupt: &'a Arc<AtomicBool>,
    pub cancel: &'a CancellationToken,
    pub now: TimestampMs,
}

pub(in crate::deep_research) async fn complete_json_with_retry<T, F>(
    context: &JsonCallContext<'_>,
    mut request: ModelRequest,
    parse: F,
) -> Result<JsonCallResult<T>, DeepResearchError>
where
    F: Fn(&str) -> Result<T, DeepResearchError>,
{
    let JsonCallContext {
        provider,
        events,
        usage_recorder,
        interrupt,
        cancel,
        now,
    } = *context;
    let mut total_tokens_spent = 0u64;
    let mut any_estimated = false;
    for attempt in 0..=MAX_JSON_RETRIES {
        if interrupt.load(Ordering::Relaxed) || cancel.is_cancelled() {
            return Err(DeepResearchError::Interrupted);
        }
        let started = std::time::Instant::now();
        let response = provider
            .complete_cancellable(&request, cancel.child_token())
            .await;
        let response = match response {
            Ok(response) => response,
            Err(error) if error.kind == ProviderErrorKind::Cancelled => {
                return Err(DeepResearchError::Interrupted);
            }
            Err(error) => return Err(DeepResearchError::from(error)),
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
            Err(DeepResearchError::ModelResponse { stage, detail })
                if attempt < MAX_JSON_RETRIES =>
            {
                request
                    .messages
                    .push(ModelMessage::Assistant { text: raw_text });
                let subject = format!("{stage} response");
                request.messages.push(ModelMessage::User {
                    text: render_template(
                        prompt_text(JSON_RETRY_PROMPT),
                        &[("subject", &subject), ("detail", &detail)],
                    ),
                });
            }
            Err(error) => return Err(error),
        }
    }
    Err(DeepResearchError::ModelResponse {
        stage: "json_retry".to_owned(),
        detail: "exhausted JSON format retries".to_owned(),
    })
}
