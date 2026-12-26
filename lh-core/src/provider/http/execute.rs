use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use tokio_util::sync::CancellationToken;

use super::{HttpClient, HttpRequest, HttpResponse};
use crate::provider::{
    ModelResponse, ModelStreamEvent, ProviderError, RetryPatience,
    formats::{WireFormat, drive_stream},
    resilience::{HealthKey, Retries, classify_response, read_answer},
};

pub(crate) struct ExecuteRequest<'a> {
    pub http: &'a HttpClient,
    pub format: &'a dyn WireFormat,
    pub provider: &'a str,
    pub model: &'a str,
    pub request: &'a HttpRequest,
    pub patience: RetryPatience,
}

pub(crate) struct LookupRequest<'a> {
    pub http: &'a HttpClient,
    pub provider: &'a str,
    pub model: Option<&'a str>,
    pub request: &'a HttpRequest,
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
    let on_pause = |pause| events(ModelStreamEvent::RequestPaused(pause));
    let mut retries = Retries::new(spec.patience, &on_pause, cancel).sharing(
        spec.http.health(),
        HealthKey {
            provider: spec.provider.to_owned(),
            model: Some(spec.model.to_owned()),
        },
    );
    loop {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled(spec.provider));
        }
        retries.wait_for_others().await?;
        let sent_at = Instant::now();
        let result = run_once(spec, &attempt_control).await;
        let error = match result {
            Err(error) if error.is_retryable() => error,
            settled => {
                retries.succeeded(sent_at);
                return settled;
            }
        };
        let answer_started = answer_started.swap(false, Ordering::Relaxed);
        earlier_answer_shown.fetch_or(answer_started, Ordering::Relaxed);
        retries.pause_after(&error, answer_started).await?;
    }
}

pub(crate) async fn look_up(spec: &LookupRequest<'_>) -> Result<HttpResponse, ProviderError> {
    let never_cancelled = CancellationToken::new();
    let mut retries = Retries::new(RetryPatience::Brief, &|_| {}, &never_cancelled).sharing(
        spec.http.health(),
        HealthKey {
            provider: spec.provider.to_owned(),
            model: spec.model.map(str::to_owned),
        },
    );
    loop {
        retries.wait_for_others().await?;
        let sent_at = Instant::now();
        let error = match look_up_once(spec).await {
            Err(error) if error.is_retryable() => error,
            settled => {
                retries.succeeded(sent_at);
                return settled;
            }
        };
        retries.pause_after(&error, false).await?;
    }
}

async fn look_up_once(spec: &LookupRequest<'_>) -> Result<HttpResponse, ProviderError> {
    let response = spec
        .http
        .send(spec.request)
        .await
        .map_err(|error| error.of_provider(spec.provider))?;
    if response.status >= 400 {
        return Err(classify_response(
            spec.provider,
            &response.meta,
            &response.body,
        ));
    }
    Ok(response)
}

async fn run_once(
    spec: &ExecuteRequest<'_>,
    control: &StreamControl<'_>,
) -> Result<ModelResponse, ProviderError> {
    let mut stream = spec
        .http
        .stream(spec.request, control.cancel)
        .await
        .map_err(|error| error.of_provider(spec.provider))?;
    if stream.meta().status >= 400 {
        let meta = stream.meta().clone();
        let body = stream
            .read_body(control.cancel)
            .await
            .map_err(|error| error.of_provider(spec.provider))?;
        return Err(classify_response(spec.provider, &meta, &body));
    }
    if stream.is_json() {
        let body = stream
            .read_body(control.cancel)
            .await
            .map_err(|error| error.of_provider(spec.provider))?;
        let response = spec
            .format
            .parse_response(spec.provider, &read_answer(spec.provider, &body)?)?;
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
