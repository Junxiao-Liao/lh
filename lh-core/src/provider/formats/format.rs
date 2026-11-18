//! The wire-format contract: pure request translation, response and tool-call
//! translation, usage normalization and error classification. A format names no
//! vendor; it receives the model's capability set and translates the canonical
//! request. The credential and the HTTP exchange live outside the format.

use base64::{Engine, engine::general_purpose::STANDARD};
use rust_i18n::t;
use serde_json::Value;

use crate::provider::{
    ImagePart, ModelCapabilities, ModelRequest, ModelResponse, ProviderError, ThinkingValue,
    http::{HttpRequest, SseStream},
    select_level,
    strings::IMAGE_DOWNGRADED,
};

/// Images ride only to models whose catalog declares image input; anything
/// else (including unknown) gets a text note instead of a provider error.
pub(crate) fn vision_enabled(capabilities: &ModelCapabilities) -> bool {
    capabilities.input_image == Some(true)
}

pub(crate) fn image_note() -> String {
    t!(IMAGE_DOWNGRADED).to_string()
}

pub(crate) fn data_url(part: &ImagePart) -> String {
    format!("data:{};base64,{}", part.mime, STANDARD.encode(&part.bytes))
}

pub trait WireFormat: Send + Sync {
    fn name(&self) -> &'static str;

    fn endpoint(&self, base_url: &str) -> String;

    fn build_request(
        &self,
        base_url: &str,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<HttpRequest, ProviderError>;

    fn uses_stream(&self) -> bool;

    fn parse_response(&self, provider: &str, body: &str) -> Result<ModelResponse, ProviderError>;

    fn parse_stream(
        &self,
        provider: &str,
        stream: &mut SseStream,
    ) -> Result<ModelResponse, ProviderError>;

    fn classify_error(&self, provider: &str, status: u16, body: &str) -> ProviderError {
        classify_status(provider, status, body)
    }
}

/// Selects the thinking level token for a request, or `None` for off. A
/// non-zero value against a model that declares no levels is refused by name.
pub(crate) fn selected_level(
    provider: &str,
    request: &ModelRequest,
    capabilities: &ModelCapabilities,
) -> Result<Option<String>, ProviderError> {
    let value = ThinkingValue::new(request.thinking).unwrap_or(ThinkingValue::OFF);
    let index = select_level(value, &capabilities.thinking_levels);
    match index {
        Some(index) => Ok(Some(capabilities.thinking_levels[index].clone())),
        None if value.is_off() => Ok(None),
        None => Err(ProviderError::invalid_request(
            provider,
            format!("model {} accepts no thinking level", request.model),
        )),
    }
}

/// Maps an HTTP status to a failure class and extracts a diagnostic message from
/// the body. The body is server error text, never a credential.
pub(crate) fn classify_status(provider: &str, status: u16, body: &str) -> ProviderError {
    let detail = error_detail(body);
    match status {
        401 | 403 => ProviderError::authentication(provider, detail),
        429 => ProviderError::quota(provider, detail),
        400 | 404 | 422 => ProviderError::invalid_request(provider, detail),
        500 | 502 | 503 | 529 => ProviderError::outage(provider, detail),
        _ => ProviderError::outage(provider, detail),
    }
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
