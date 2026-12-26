use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use rust_i18n::t;
use serde_json::Value;

use crate::provider::{
    ImagePart, ModelCapabilities, ModelRequest, ModelResponse, ModelStreamEvent, ProviderError,
    ThinkingValue,
    http::{HttpRequest, SseEvent},
    select_level,
    strings::IMAGE_DOWNGRADED,
};

pub(crate) fn vision_enabled(capabilities: &ModelCapabilities) -> bool {
    capabilities.input_image == Some(true)
}

pub(crate) fn image_note() -> String {
    t!(IMAGE_DOWNGRADED).to_string()
}

pub(crate) fn data_url(part: &ImagePart) -> String {
    format!("data:{};base64,{}", part.mime, STANDARD.encode(&part.bytes))
}

pub(crate) trait StreamDecoder: Send {
    fn on_event(
        &mut self,
        event: &SseEvent,
        events: &dyn Fn(ModelStreamEvent),
    ) -> Result<bool, ProviderError>;

    fn finish(self: Box<Self>) -> Result<ModelResponse, ProviderError>;
}

pub(crate) trait WireFormat: Send + Sync {
    fn name(&self) -> &'static str;

    fn endpoint(&self, base_url: &str) -> String;

    fn build_request(
        &self,
        base_url: &str,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<HttpRequest, ProviderError>;

    fn parse_response(&self, provider: &str, body: &str) -> Result<ModelResponse, ProviderError>;

    fn new_stream_decoder(&self, provider: &str) -> Box<dyn StreamDecoder>;

    fn classify_error(&self, provider: &str, status: u16, body: &str) -> ProviderError {
        classify_status(provider, status, body)
    }
}

pub(crate) fn selected_level(
    provider: &str,
    request: &ModelRequest,
    capabilities: &ModelCapabilities,
) -> Result<Option<String>, ProviderError> {
    let value = ThinkingValue::new(request.thinking).unwrap_or(ThinkingValue::OFF);
    if value.is_off() {
        return Ok(None);
    }
    if let Some(level) = select_level(value, &capabilities.thinking_levels)
        .and_then(|index| capabilities.thinking_levels.get(index))
    {
        return Ok(Some(level.clone()));
    }
    let _ = provider;
    let (inferred_levels, _) = crate::provider::catalog::infer_thinking(&request.model, None);
    if let Some(level) =
        select_level(value, &inferred_levels).and_then(|index| inferred_levels.get(index))
    {
        return Ok(Some(level.clone()));
    }
    Ok(None)
}

pub(crate) fn classify_status(provider: &str, status: u16, body: &str) -> ProviderError {
    let raw_detail = error_detail(body);
    let detail = if raw_detail.trim().is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {raw_detail}")
    };
    if matches!(status, 400 | 413 | 422) && is_context_length_exceeded(body, &raw_detail) {
        return ProviderError::context_length_exceeded(provider, detail);
    }
    if status == 400 && rejects_replayed_reasoning(body) {
        return ProviderError::rejected_reasoning(provider, detail);
    }
    if status == 402 || names_missing_credit(body) {
        return ProviderError::credit(provider, detail);
    }
    match status {
        401 | 403 => ProviderError::authentication(provider, detail),
        429 => ProviderError::quota(provider, detail),
        408 | 409 | 425 | 500.. => ProviderError::outage(provider, detail),
        _ => ProviderError::invalid_request(provider, detail),
    }
}

fn names_missing_credit(body: &str) -> bool {
    error_code(body).is_some_and(|code| {
        code == "insufficient_quota" || code.starts_with("billing") || code == "usage_not_included"
    })
}

fn error_code(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    value
        .pointer("/error/code")
        .and_then(Value::as_str)
        .or_else(|| value.pointer("/error/type").and_then(Value::as_str))
        .or_else(|| value.get("code").and_then(Value::as_str))
        .map(str::to_ascii_lowercase)
}

pub(crate) fn retry_after_in_body(body: &str) -> Option<Duration> {
    let value: Value = serde_json::from_str(body).ok()?;
    let until_reset = value
        .pointer("/error/resets_in_seconds")
        .and_then(Value::as_f64);
    let retry_delay = || {
        value
            .pointer("/error/details")?
            .as_array()?
            .iter()
            .find_map(|detail| detail.get("retryDelay")?.as_str()?.strip_suffix('s'))?
            .parse()
            .ok()
    };
    until_reset
        .or_else(retry_delay)
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
}

pub(crate) fn is_context_length_exceeded(body: &str, detail: &str) -> bool {
    if error_code(body).is_some_and(|code| {
        matches!(
            code.as_str(),
            "context_length_exceeded" | "max_tokens_exceeded" | "string_above_max_length"
        )
    }) {
        return true;
    }
    let lowered = detail.to_ascii_lowercase();
    lowered.contains("context_length_exceeded")
        || lowered.contains("prompt is too long")
        || lowered.contains("maximum context length")
        || lowered.contains("exceeds the maximum number of tokens")
        || lowered.contains("input token count exceeds")
        || lowered.contains("too many tokens")
        || lowered.contains("request too large")
        || (lowered.contains("context window")
            && (lowered.contains("exceed")
                || lowered.contains("limit")
                || lowered.contains("overflow")))
        || (lowered.contains("token limit") && lowered.contains("exceed"))
}

fn rejects_replayed_reasoning(body: &str) -> bool {
    let lowered = body.to_ascii_lowercase();
    lowered.contains("signature") && lowered.contains("thinking")
}

pub(crate) fn error_detail(body: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(body)
        && let Some(message) = value
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| value.get("detail").and_then(Value::as_str))
            .or_else(|| value.get("message").and_then(Value::as_str))
    {
        return truncate(message);
    }
    truncate(body)
}

fn truncate(text: &str) -> String {
    text.chars().take(500).collect()
}

pub(crate) fn join_base(base_url: &str, path: &str) -> String {
    format!("{}/{}", base_url.trim_end_matches('/'), path)
}
