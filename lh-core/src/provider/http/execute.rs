use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::{HttpClient, HttpError, HttpRequest, RetryPolicy};
use crate::provider::{
    ModelResponse, ModelStreamEvent, ProviderError,
    formats::{WireFormat, drive_stream},
};

const MAX_RETRY_AFTER_MS: u64 = 60_000;

pub struct StreamControl<'a> {
    pub events: &'a (dyn Fn(ModelStreamEvent) + Send + Sync),
    pub cancel: &'a CancellationToken,
}

pub async fn execute_with_cancel(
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
    run_with_retry(
        http,
        format,
        provider,
        request,
        policy,
        format.uses_stream(),
        &control,
    )
    .await
}

pub async fn execute_stream(
    http: &HttpClient,
    format: &dyn WireFormat,
    provider: &str,
    request: &HttpRequest,
    policy: RetryPolicy,
    events: &(dyn Fn(ModelStreamEvent) + Send + Sync),
    cancel: &CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let control = StreamControl { events, cancel };
    run_with_retry(http, format, provider, request, policy, true, &control).await
}

struct AttemptFailure {
    error: ProviderError,
    retry_after_ms: Option<u64>,
}

async fn run_with_retry(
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
        if control.cancel.is_cancelled() {
            return Err(ProviderError::cancelled(provider));
        }
        match run_once(http, format, provider, request, streamed, control).await {
            Ok(response) => return Ok(response),
            Err(failure) if failure.error.is_retryable() && policy.allows(attempt) => {
                let delay_ms = failure
                    .retry_after_ms
                    .map(|ms| ms.min(MAX_RETRY_AFTER_MS))
                    .unwrap_or_else(|| policy.delay_ms(attempt));
                tokio::select! {
                    biased;
                    _ = control.cancel.cancelled() => {
                        return Err(ProviderError::cancelled(provider));
                    }
                    _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
                }
            }
            Err(failure) => return Err(failure.error),
        }
    }
}

async fn run_once(
    http: &HttpClient,
    format: &dyn WireFormat,
    provider: &str,
    request: &HttpRequest,
    streamed: bool,
    control: &StreamControl<'_>,
) -> Result<ModelResponse, AttemptFailure> {
    if streamed {
        let mut stream = http
            .stream(request, control.cancel)
            .await
            .map_err(|error| AttemptFailure {
                error: http_error(provider, error),
                retry_after_ms: None,
            })?;
        let status = stream.status();
        let retry_after_ms = stream.retry_after_ms();
        if status >= 400 {
            let body = stream
                .read_body(control.cancel)
                .await
                .map_err(|error| AttemptFailure {
                    error: http_error(provider, error),
                    retry_after_ms: None,
                })?;
            return Err(AttemptFailure {
                error: format.classify_error(provider, status, &body),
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
                    error: http_error(provider, error),
                    retry_after_ms: None,
                })?;
            let response =
                format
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
        let decoder = format.new_stream_decoder(provider);
        drive_stream(
            provider,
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
    } else {
        let response = http
            .send_cancellable(request, control.cancel)
            .await
            .map_err(|error| AttemptFailure {
                error: http_error(provider, error),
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

fn http_error(provider: &str, error: HttpError) -> ProviderError {
    match error {
        HttpError::Cancelled => ProviderError::cancelled(provider),
        HttpError::Transport(detail) => ProviderError::network(provider, detail),
    }
}
