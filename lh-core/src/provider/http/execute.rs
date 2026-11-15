//! The blocking request-execution boundary: runs a translated request through
//! the format with centralized retry/backoff and error classification. Refresh
//! on authentication failure is handled by the caller, which rebuilds the
//! request with a fresh credential and executes again.

use std::{thread, time::Duration};

use super::{HttpClient, HttpError, HttpRequest, RetryPolicy};
use crate::provider::{ModelResponse, ProviderError, formats::WireFormat};

pub fn execute(
    http: &HttpClient,
    format: &dyn WireFormat,
    provider: &str,
    request: &HttpRequest,
    policy: RetryPolicy,
) -> Result<ModelResponse, ProviderError> {
    let mut attempt = 0;
    loop {
        attempt += 1;
        let result = run_once(http, format, provider, request);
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
) -> Result<ModelResponse, ProviderError> {
    if format.uses_stream() {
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
        format.parse_stream(provider, &mut stream)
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
