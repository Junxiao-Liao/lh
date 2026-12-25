use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use tokio_util::sync::CancellationToken;

use super::{HttpClient, HttpError, HttpRequest, RetryPolicy};
use crate::provider::{
    ModelResponse, ModelStreamEvent, ProviderError,
    formats::{WireFormat, drive_stream},
};

const MAX_RETRY_AFTER_MS: u64 = 60_000;

pub(crate) struct ExecuteRequest<'a> {
    pub http: &'a HttpClient,
    pub format: &'a dyn WireFormat,
    pub provider: &'a str,
    pub request: &'a HttpRequest,
    pub policy: RetryPolicy,
}

pub(super) struct StreamControl<'a> {
    pub events: &'a (dyn Fn(ModelStreamEvent) + Send + Sync),
    pub cancel: &'a CancellationToken,
}

pub(crate) async fn execute_with_cancel(
    http: &HttpClient,
    format: &dyn WireFormat,
    provider: &str,
    request: &HttpRequest,
    policy: RetryPolicy,
    cancel: &CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let noop = |_| {};
    let control = StreamControl {
        events: &noop,
        cancel,
    };
    let spec = ExecuteRequest {
        http,
        format,
        provider,
        request,
        policy,
    };
    run_with_retry(&spec, format.uses_stream(), &control).await
}

pub(crate) async fn execute_stream(
    spec: &ExecuteRequest<'_>,
    events: &(dyn Fn(ModelStreamEvent) + Send + Sync),
    cancel: &CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let control = StreamControl { events, cancel };
    run_with_retry(spec, true, &control).await
}

struct AttemptFailure {
    error: ProviderError,
    retry_after_ms: Option<u64>,
}

async fn run_with_retry(
    spec: &ExecuteRequest<'_>,
    streamed: bool,
    control: &StreamControl<'_>,
) -> Result<ModelResponse, ProviderError> {
    let answer_started = AtomicBool::new(false);
    let earlier_answer_shown = AtomicBool::new(false);
    let events = |event: ModelStreamEvent| {
        if event.is_answer_part() {
            if earlier_answer_shown.swap(false, Ordering::Relaxed) {
                (control.events)(ModelStreamEvent::AnswerRestarted);
            }
            answer_started.store(true, Ordering::Relaxed);
        }
        (control.events)(event);
    };
    let attempt_control = StreamControl {
        events: &events,
        cancel: control.cancel,
    };
    let mut attempt = 0;
    loop {
        attempt += 1;
        if control.cancel.is_cancelled() {
            return Err(ProviderError::cancelled(spec.provider));
        }
        match run_once(spec, streamed, &attempt_control).await {
            Ok(response) => return Ok(response),
            Err(failure) if failure.error.is_retryable() && spec.policy.allows(attempt) => {
                earlier_answer_shown
                    .store(answer_started.load(Ordering::Relaxed), Ordering::Relaxed);
                let delay_ms = failure.retry_after_ms.map_or_else(
                    || spec.policy.delay_ms(attempt),
                    |ms| ms.min(MAX_RETRY_AFTER_MS),
                );
                tokio::select! {
                    biased;
                    _ = control.cancel.cancelled() => {
                        return Err(ProviderError::cancelled(spec.provider));
                    }
                    _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                }
            }
            Err(failure) => return Err(failure.error),
        }
    }
}

async fn run_once(
    spec: &ExecuteRequest<'_>,
    streamed: bool,
    control: &StreamControl<'_>,
) -> Result<ModelResponse, AttemptFailure> {
    if streamed {
        run_once_streamed(spec, control).await
    } else {
        run_once_buffered(spec, control).await
    }
}

async fn run_once_streamed(
    spec: &ExecuteRequest<'_>,
    control: &StreamControl<'_>,
) -> Result<ModelResponse, AttemptFailure> {
    let mut stream = spec
        .http
        .stream(spec.request, control.cancel)
        .await
        .map_err(|error| AttemptFailure {
            error: http_error(spec.provider, error),
            retry_after_ms: None,
        })?;
    let status = stream.status();
    let retry_after_ms = stream.retry_after_ms();
    if status >= 400 {
        let body = stream
            .read_body(control.cancel)
            .await
            .map_err(|error| AttemptFailure {
                error: http_error(spec.provider, error),
                retry_after_ms: None,
            })?;
        return Err(AttemptFailure {
            error: spec.format.classify_error(spec.provider, status, &body),
            retry_after_ms: matches!(status, 429 | 503)
                .then_some(retry_after_ms)
                .flatten(),
        });
    }
    if stream.is_json() {
        let body = stream
            .read_body(control.cancel)
            .await
            .map_err(|error| AttemptFailure {
                error: http_error(spec.provider, error),
                retry_after_ms: None,
            })?;
        let response = spec
            .format
            .parse_response(spec.provider, &body)
            .map_err(|error| AttemptFailure {
                error,
                retry_after_ms: None,
            })?;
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
    .map_err(|error| AttemptFailure {
        error,
        retry_after_ms: None,
    })
}

async fn run_once_buffered(
    spec: &ExecuteRequest<'_>,
    control: &StreamControl<'_>,
) -> Result<ModelResponse, AttemptFailure> {
    let response = spec
        .http
        .send_cancellable(spec.request, control.cancel)
        .await
        .map_err(|error| AttemptFailure {
            error: http_error(spec.provider, error),
            retry_after_ms: None,
        })?;
    if response.status >= 400 {
        return Err(AttemptFailure {
            error: spec
                .format
                .classify_error(spec.provider, response.status, &response.body),
            retry_after_ms: matches!(response.status, 429 | 503)
                .then_some(response.retry_after_ms)
                .flatten(),
        });
    }
    spec.format
        .parse_response(spec.provider, &response.body)
        .map_err(|error| AttemptFailure {
            error,
            retry_after_ms: None,
        })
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
    }
}
