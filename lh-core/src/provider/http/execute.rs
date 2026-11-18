//! The blocking request-execution boundary: runs a translated request through
//! the format with centralized retry/backoff and error classification. Refresh
//! on authentication failure is handled by the caller, which rebuilds the
//! request with a fresh credential and executes again.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use super::{HttpClient, HttpError, HttpRequest, RetryPolicy};
use crate::provider::{
    ModelResponse, ModelStreamEvent, ProviderError, formats::WireFormat,
};

/// The live-view controls of one execution: where increments go and the flag
/// that stops the parse between wire events.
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
    let control = StreamControl {
        events: &|_| {},
        cancel: &never,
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

/// The streaming execution boundary: live increments reach `events` from the
/// blocking parse thread, and `cancel` stops the parse between wire events.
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
        let result = run_once(http, format, provider, request, streamed, control);
        match result {
            Ok(response) => return Ok(response),
            Err(error) if error.is_retryable() && policy.allows(attempt) => {
                thread::sleep(Duration::from_millis(policy.delay_ms(attempt)));
            }
            Err(error) => return Err(error),
        }
    }
}

fn run_once(
    http: &HttpClient,
    format: &dyn WireFormat,
    provider: &str,
    request: &HttpRequest,
    streamed: bool,
    control: &StreamControl<'_>,
) -> Result<ModelResponse, ProviderError> {
    if streamed {
        let mut stream = http
            .stream(request)
            .map_err(|error| network(provider, error))?;
        let status = stream.status();
        if status >= 400 {
            let body = stream
                .read_body()
                .map_err(|error| network(provider, error))?;
            return Err(format.classify_error(provider, status, &body));
        }
        format.parse_stream(provider, &mut stream, control.events, control.cancel)
    } else {
        let response = http
            .send(request)
            .map_err(|error| network(provider, error))?;
        if response.status >= 400 {
            return Err(format.classify_error(provider, response.status, &response.body));
        }
        format.parse_response(provider, &response.body)
    }
}

fn network(provider: &str, error: HttpError) -> ProviderError {
    ProviderError::network(provider, error.to_string())
}