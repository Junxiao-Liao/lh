use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use super::{HttpClient, HttpError, HttpRequest, RetryPolicy};
use crate::provider::{
    ModelResponse, ModelStreamEvent, ProviderError, formats::WireFormat,
};

const MAX_RETRY_AFTER_MS: u64 = 60_000;
const CANCEL_POLL_MS: u64 = 25;

pub struct StreamControl<'a> {
    pub events: &'a dyn Fn(ModelStreamEvent),
    pub cancel: &'a AtomicBool,
}

pub fn execute(
    http: &HttpClient,
    format: &dyn WireFormat,
    provider: &str,
    request: &HttpRequest,
    policy: RetryPolicy,
) -> Result<ModelResponse, ProviderError> {
    let never = AtomicBool::new(false);
    execute_with_cancel(http, format, provider, request, policy, &never)
}

pub fn execute_with_cancel(
    http: &HttpClient,
    format: &dyn WireFormat,
    provider: &str,
    request: &HttpRequest,
    policy: RetryPolicy,
    cancel: &AtomicBool,
) -> Result<ModelResponse, ProviderError> {
    let control = StreamControl {
        events: &|_| {},
        cancel,
    };
    run_with_retry(
        http,
        format,
        provider,
        request,
        policy,
        format.uses_stream(),
        &control,
    )
}

pub fn execute_stream(
    http: &HttpClient,
    format: &dyn WireFormat,
    provider: &str,
    request: &HttpRequest,
    policy: RetryPolicy,
    events: &dyn Fn(ModelStreamEvent),
    cancel: &AtomicBool,
) -> Result<ModelResponse, ProviderError> {
    let control = StreamControl { events, cancel };
    run_with_retry(http, format, provider, request, policy, true, &control)
}

struct AttemptFailure {
    error: ProviderError,
    retry_after_ms: Option<u64>,
}

fn run_with_retry(
    http: &HttpClient,
    format: &dyn WireFormat,
    provider: &str,
    request: &HttpRequest,
    policy: RetryPolicy,
    streamed: bool,
    control: &StreamControl<'_>,
) -> Result<ModelResponse, ProviderError> {
    let mut attempt = 0;
    loop {
        attempt += 1;
        if control.cancel.load(Ordering::Relaxed) {
            return Err(ProviderError::cancelled(provider));
        }
        match run_once(http, format, provider, request, streamed, control) {
            Ok(response) => return Ok(response),
            Err(failure) if failure.error.is_retryable() && policy.allows(attempt) => {
                let delay_ms = failure
                    .retry_after_ms
                    .map(|ms| ms.min(MAX_RETRY_AFTER_MS))
                    .unwrap_or_else(|| policy.delay_ms(attempt));
                if !sleep_cancellable(delay_ms, control.cancel) {
                    return Err(ProviderError::cancelled(provider));
                }
            }
            Err(failure) => return Err(failure.error),
        }
    }
}

fn sleep_cancellable(delay_ms: u64, cancel: &AtomicBool) -> bool {
    let mut remaining = delay_ms;
    while remaining > 0 {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let slice = remaining.min(CANCEL_POLL_MS);
        thread::sleep(Duration::from_millis(slice));
        remaining -= slice;
    }
    !cancel.load(Ordering::Relaxed)
}

fn run_once(
    http: &HttpClient,
    format: &dyn WireFormat,
    provider: &str,
    request: &HttpRequest,
    streamed: bool,
    control: &StreamControl<'_>,
) -> Result<ModelResponse, AttemptFailure> {
    if streamed {
        let mut stream = http.stream(request).map_err(|error| AttemptFailure {
            error: network(provider, error),
            retry_after_ms: None,
        })?;
        let status = stream.status();
        let retry_after_ms = stream.retry_after_ms();
        if status >= 400 {
            let body = stream.read_body().map_err(|error| AttemptFailure {
                error: network(provider, error),
                retry_after_ms: None,
            })?;
            return Err(AttemptFailure {
                error: format.classify_error(provider, status, &body),
                retry_after_ms: matches!(status, 429 | 503).then_some(retry_after_ms).flatten(),
            });
        }
        if stream.is_json() {
            let body = stream.read_body().map_err(|error| AttemptFailure {
                error: network(provider, error),
                retry_after_ms: None,
            })?;
            let response = format
                .parse_response(provider, &body)
                .map_err(|error| AttemptFailure {
                    error,
                    retry_after_ms: None,
                })?;
            for block in &response.reasoning {
                if let Some(text) = &block.text
                    && !text.is_empty()
                {
                    (control.events)(ModelStreamEvent::ThinkingDelta(text.clone()));
                }
            }
            if let Some(text) = &response.text {
                (control.events)(ModelStreamEvent::TextDelta(text.clone()));
            }
            for (index, call) in response.tool_calls.iter().enumerate() {
                (control.events)(ModelStreamEvent::ToolCallDelta {
                    index,
                    call_id: Some(call.call_id.clone()),
                    tool_name: Some(call.tool_name.clone()),
                    arguments_delta: call.arguments.clone(),
                });
            }
            if let Some(usage) = response.usage {
                (control.events)(ModelStreamEvent::Usage(usage));
            }
            return Ok(response);
        }
        format
            .parse_stream(provider, &mut stream, control.events, control.cancel)
            .map_err(|error| AttemptFailure {
                error,
                retry_after_ms: None,
            })
    } else {
        let response = http.send(request).map_err(|error| AttemptFailure {
            error: network(provider, error),
            retry_after_ms: None,
        })?;
        if response.status >= 400 {
            return Err(AttemptFailure {
                error: format.classify_error(provider, response.status, &response.body),
                retry_after_ms: matches!(response.status, 429 | 503)
                    .then_some(response.retry_after_ms)
                    .flatten(),
            });
        }
        format
            .parse_response(provider, &response.body)
            .map_err(|error| AttemptFailure {
                error,
                retry_after_ms: None,
            })
    }
}

fn network(provider: &str, error: HttpError) -> ProviderError {
    ProviderError::network(provider, error.to_string())
}
