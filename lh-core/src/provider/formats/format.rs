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

    fn output_tokens_asked_for(
        &self,
        _request: &ModelRequest,
        _capabilities: &ModelCapabilities,
    ) -> Option<u64> {
        None
    }

    fn parse_response(
        &self,
        provider: &str,
        answer: &Value,
    ) -> Result<ModelResponse, ProviderError>;

    fn new_stream_decoder(&self, provider: &str) -> Box<dyn StreamDecoder>;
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

pub(crate) fn join_base(base_url: &str, path: &str) -> String {
    format!("{}/{}", base_url.trim_end_matches('/'), path)
}
