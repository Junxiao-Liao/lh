use std::sync::atomic::{AtomicBool, Ordering};

use tokio_util::sync::CancellationToken;

use super::{FailedAttempt, HttpClient, HttpError, HttpRequest, Retries};
use crate::provider::{
    ModelResponse, ModelStreamEvent, ProviderError, RetryPatience,
    formats::{WireFormat, drive_stream, retry_after_in_body},
};

pub(crate) struct ExecuteRequest<'a> {
    pub http: &'a HttpClient,
    pub format: &'a dyn WireFormat,
    pub provider: &'a str,
    pub request: &'a HttpRequest,
    pub patience: RetryPatience,
}

struct StreamControl<'a> {
    events: &'a (dyn Fn(ModelStreamEvent) + Send + Sync),
    cancel: &'a CancellationToken,
}

pub(crate) async fn execute_stream(
    spec: &ExecuteRequest<'_>,
    events: &(dyn Fn(ModelStreamEvent) + Send + Sync),
    cancel: &CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let answer_started = AtomicBool::new(false);
    let earlier_answer_shown = AtomicBool::new(false);
    let noting_events = |event: ModelStreamEvent| {
        if event.is_answer_part() {
            if earlier_answer_shown.swap(false, Ordering::Relaxed) {
                events(ModelStreamEvent::AnswerRestarted);
            }
            answer_started.store(true, Ordering::Relaxed);
        }
        events(event);
    };
    let attempt_control = StreamControl {
        events: &noting_events,
        cancel,
    };
    let mut retries = Retries::new(spec.patience);
    loop {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled(spec.provider));
        }
        let failure = match run_once(spec, &attempt_control).await {
            Ok(response) => return Ok(response),
            Err(failure) => failure,
        };
        let answer_started = answer_started.swap(false, Ordering::Relaxed);
        earlier_answer_shown.fetch_or(answer_started, Ordering::Relaxed);
        let on_pause = |pause| events(ModelStreamEvent::RequestPaused(pause));
        retries
            .pause_after(failure, answer_started, &on_pause, cancel)
            .await?;
    }
}

async fn run_once(
    spec: &ExecuteRequest<'_>,
    control: &StreamControl<'_>,
) -> Result<ModelResponse, FailedAttempt> {
    let mut stream = spec
        .http
        .stream(spec.request, control.cancel)
        .await
        .map_err(|error| http_error(spec.provider, error))?;
    let status = stream.status();
    if status >= 400 {
        let retry_after = stream.retry_after();
        let body = stream
            .read_body(control.cancel)
            .await
            .map_err(|error| http_error(spec.provider, error))?;
        return Err(FailedAttempt {
            retry_after: retry_after.or_else(|| retry_after_in_body(&body)),
            error: spec.format.classify_error(spec.provider, status, &body),
        });
    }
    if stream.is_json() {
        let body = stream
            .read_body(control.cancel)
            .await
            .map_err(|error| http_error(spec.provider, error))?;
        let response = spec.format.parse_response(spec.provider, &body)?;
        emit_response_events(&response, control.events);
        return Ok(response);
    }
    let decoder = spec.format.new_stream_decoder(spec.provider);
    drive_stream(
        spec.provider,
        decoder,
        &mut stream,
        control.events,
        control.cancel,
    )
    .await
    .map_err(FailedAttempt::from)
}

fn emit_response_events(
    response: &ModelResponse,
    events: &(dyn Fn(ModelStreamEvent) + Send + Sync),
) {
    for block in &response.reasoning {
        if let Some(text) = &block.text
            && !text.is_empty()
        {
            events(ModelStreamEvent::ThinkingDelta(text.clone()));
        }
    }
    if let Some(text) = &response.text {
        events(ModelStreamEvent::TextDelta(text.clone()));
    }
    for (index, call) in response.tool_calls.iter().enumerate() {
        events(ModelStreamEvent::ToolCallDelta {
            index,
            call_id: Some(call.call_id.clone()),
            tool_name: Some(call.tool_name.clone()),
            arguments_delta: call.arguments.clone(),
        });
    }
    if let Some(usage) = response.usage {
        events(ModelStreamEvent::Usage(usage));
    }
}

fn http_error(provider: &str, error: HttpError) -> ProviderError {
    match error {
        HttpError::Cancelled => ProviderError::cancelled(provider),
        HttpError::Transport(detail) => ProviderError::network(provider, detail),
        HttpError::InvalidRequest(detail) => ProviderError::invalid_request(provider, detail),
    }
}
