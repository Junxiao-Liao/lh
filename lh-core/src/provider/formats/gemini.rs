use rust_i18n::t;
use std::collections::HashMap;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Map, Value, json};

use super::format::{StreamDecoder, WireFormat, join_base, selected_level};
use crate::provider::{
    FinishReason, ModelCapabilities, ModelMessage, ModelRequest, ModelResponse, ModelStreamEvent,
    ProviderError, ReasoningBlock, ResponseFormat, ThinkingStyle, ToolCall, ToolUse, Usage,
    http::{HttpRequest, SseEvent},
};

pub(crate) struct Gemini;

impl WireFormat for Gemini {
    fn name(&self) -> &'static str {
        "gemini"
    }

    fn endpoint(&self, base_url: &str) -> String {
        join_base(base_url, "models")
    }

    fn build_request(
        &self,
        base_url: &str,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<HttpRequest, ProviderError> {
        let body = self.body(request, capabilities)?;
        let url = format!(
            "{}/{}:generateContent",
            self.endpoint(base_url),
            request.model
        );
        Ok(HttpRequest::post(url, "application/json", body.to_string()))
    }

    fn build_stream_request(
        &self,
        base_url: &str,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<HttpRequest, ProviderError> {
        let body = self.body(request, capabilities)?;
        let url = format!(
            "{}/{}:streamGenerateContent?alt=sse",
            self.endpoint(base_url),
            request.model
        );
        Ok(HttpRequest::post(url, "application/json", body.to_string()))
    }

    fn uses_stream(&self) -> bool {
        false
    }

    fn parse_response(&self, provider: &str, body: &str) -> Result<ModelResponse, ProviderError> {
        let value: Value = serde_json::from_str(body)
            .map_err(|error| ProviderError::invalid_request(provider, error.to_string()))?;
        let candidate = value.pointer("/candidates/0").ok_or_else(|| {
            ProviderError::invalid_request(
                provider,
                t!(crate::provider::strings::RESPONSE_NO_CANDIDATE).as_ref(),
            )
        })?;
        let mut text_parts = Vec::new();
        let mut tool_calls = Vec::new();
        let mut reasoning = Vec::new();
        if let Some(parts) = candidate
            .pointer("/content/parts")
            .and_then(Value::as_array)
        {
            extract_parts(
                parts,
                &mut text_parts,
                &mut tool_calls,
                &mut reasoning,
                &|_| {},
            );
        }
        let usage = value.get("usageMetadata").map(parse_usage);
        let finish_reason = candidate
            .get("finishReason")
            .and_then(Value::as_str)
            .map(|reason| parse_finish_reason(reason, !tool_calls.is_empty()));
        Ok(ModelResponse {
            text: if text_parts.is_empty() {
                None
            } else {
                Some(text_parts.concat())
            },
            tool_calls,
            usage,
            finish_reason,
            reasoning,
            protocol: None,
            thinking_level: None,
        })
    }

    fn new_stream_decoder(&self, provider: &str) -> Box<dyn StreamDecoder> {
        Box::new(GeminiStreamDecoder {
            provider: provider.to_owned(),
            text_parts: Vec::new(),
            tool_calls: Vec::new(),
            reasoning: Vec::new(),
            usage: None,
            finish_reason: None,
        })
    }
}

struct GeminiStreamDecoder {
    provider: String,
    text_parts: Vec<String>,
    tool_calls: Vec<ToolCall>,
    reasoning: Vec<ReasoningBlock>,
    usage: Option<Usage>,
    finish_reason: Option<FinishReason>,
}

impl StreamDecoder for GeminiStreamDecoder {
    fn on_event(
        &mut self,
        event: &SseEvent,
        events: &dyn Fn(ModelStreamEvent),
    ) -> Result<bool, ProviderError> {
        if event.data.trim().is_empty() || event.data == "[DONE]" {
            return Ok(false);
        }
        let data: Value = serde_json::from_str(&event.data)
            .map_err(|error| ProviderError::invalid_request(&self.provider, error.to_string()))?;
        if let Some(meta) = data.get("usageMetadata") {
            let parsed = parse_usage(meta);
            events(ModelStreamEvent::Usage(parsed));
            self.usage = Some(parsed);
        }
        let Some(candidate) = data.pointer("/candidates/0") else {
            return Ok(false);
        };
        if let Some(parts) = candidate
            .pointer("/content/parts")
            .and_then(Value::as_array)
        {
            extract_parts(
                parts,
                &mut self.text_parts,
                &mut self.tool_calls,
                &mut self.reasoning,
                events,
            );
        }
        if let Some(reason) = candidate.get("finishReason").and_then(Value::as_str) {
            self.finish_reason = Some(parse_finish_reason(reason, !self.tool_calls.is_empty()));
        }
        Ok(false)
    }

    fn finish(self: Box<Self>) -> Result<ModelResponse, ProviderError> {
        Ok(ModelResponse {
            text: if self.text_parts.is_empty() {
                None
            } else {
                Some(self.text_parts.concat())
            },
            tool_calls: self.tool_calls,
            usage: self.usage,
            finish_reason: self.finish_reason,
            reasoning: self.reasoning,
            protocol: None,
            thinking_level: None,
        })
    }
}

impl Gemini {
    fn body(
        &self,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<Value, ProviderError> {
        let contents = build_contents(&request.messages, capabilities);
        let mut body = Map::new();
        body.insert("contents".to_owned(), Value::Array(contents));
        if !request.system.is_empty() {
            body.insert(
                "systemInstruction".to_owned(),
                json!({ "parts": [{ "text": request.system.join("\n\n") }] }),
            );
        }
        if !request.tools.is_empty() {
            let declarations: Vec<Value> = request
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.input_schema,
                    })
                })
                .collect();
            body.insert(
                "tools".to_owned(),
                json!([{ "functionDeclarations": declarations }]),
            );
            if request.tool_use == ToolUse::Forbidden {
                body.insert(
                    "toolConfig".to_owned(),
                    json!({ "functionCallingConfig": { "mode": "NONE" } }),
                );
            }
        }
        let mut generation_config = Map::new();
        if let Some(max_output_tokens) = request.max_output_tokens {
            generation_config.insert("maxOutputTokens".to_owned(), json!(max_output_tokens));
        }
        if let Some(response_format) = &request.response_format {
            generation_config.insert("responseMimeType".to_owned(), json!("application/json"));
            if let ResponseFormat::JsonSchema { schema, .. } = response_format {
                generation_config.insert("responseSchema".to_owned(), schema.clone());
            }
        }
        if let Some(level) = selected_level(self.name(), request, capabilities)? {
            let thinking_config = match capabilities.thinking_style {
                Some(ThinkingStyle::Budget) => {
                    let budget: u64 = level.parse().map_err(|_| {
                        ProviderError::invalid_request(
                            self.name(),
                            t!(
                                crate::provider::strings::THINKING_BUDGET_NOT_COUNT,
                                level = level
                            )
                            .to_string(),
                        )
                    })?;
                    json!({ "thinkingBudget": budget, "includeThoughts": true })
                }
                _ => json!({ "thinkingLevel": level, "includeThoughts": true }),
            };
            generation_config.insert("thinkingConfig".to_owned(), thinking_config);
        }
        if !generation_config.is_empty() {
            body.insert(
                "generationConfig".to_owned(),
                Value::Object(generation_config),
            );
        }
        Ok(Value::Object(body))
    }
}

fn with_thought_signature(mut part: Value, signature: Option<&str>) -> Value {
    if let (Some(sig), Some(object)) = (signature, part.as_object_mut()) {
        object.insert("thoughtSignature".to_owned(), json!(sig));
    }
    part
}

fn build_tool_result_content(
    call_names: &HashMap<String, String>,
    call_id: &str,
    text: &str,
    images: &[crate::provider::ImagePart],
    capabilities: &ModelCapabilities,
) -> Value {
    let name = call_names.get(call_id).map_or(call_id, String::as_str);
    let response_text = if !images.is_empty() && !super::format::vision_enabled(capabilities) {
        format!("{text}\n\n{}", super::format::image_note())
    } else {
        text.to_owned()
    };
    let mut parts = vec![json!({
        "functionResponse": {
            "id": call_id,
            "name": name,
            "response": { "output": response_text },
        }
    })];
    if !images.is_empty() && super::format::vision_enabled(capabilities) {
        for image in images {
            parts.push(json!({
                "inlineData": {
                    "mimeType": image.mime,
                    "data": STANDARD.encode(&image.bytes),
                }
            }));
        }
    }
    json!({ "role": "user", "parts": parts })
}

fn build_contents(messages: &[ModelMessage], capabilities: &ModelCapabilities) -> Vec<Value> {
    let mut call_names: HashMap<String, String> = HashMap::new();
    for message in messages {
        if let ModelMessage::AssistantToolCall { call } = message {
            call_names.insert(call.call_id.clone(), call.tool_name.clone());
        }
    }
    let mut contents: Vec<Value> = Vec::new();
    let mut model_parts: Vec<Value> = Vec::new();
    let mut pending_signature: Option<String> = None;
    let flush_model = |contents: &mut Vec<Value>,
                       model_parts: &mut Vec<Value>,
                       pending_signature: &mut Option<String>| {
        if let Some(sig) = pending_signature.take() {
            model_parts.push(json!({ "thoughtSignature": sig }));
        }
        if !model_parts.is_empty() {
            let parts = std::mem::take(model_parts);
            contents.push(json!({ "role": "model", "parts": parts }));
        }
    };
    for message in messages {
        match message {
            ModelMessage::AssistantReasoning { blocks } => {
                for block in blocks.iter().filter(|block| block.format == "gemini") {
                    match block.kind.as_str() {
                        "thought" => {
                            let part = json!({
                                "thought": true,
                                "text": block.text.as_deref().unwrap_or(""),
                            });
                            model_parts
                                .push(with_thought_signature(part, block.signature.as_deref()));
                        }
                        "thought_signature" => {
                            if let Some(sig) = &block.signature {
                                pending_signature = Some(sig.clone());
                            }
                        }
                        _ => {}
                    }
                }
            }
            ModelMessage::Assistant { text } => {
                let sig = pending_signature.take();
                model_parts.push(with_thought_signature(
                    json!({ "text": text }),
                    sig.as_deref(),
                ));
            }
            ModelMessage::AssistantToolCall { call } => {
                let args: Value = serde_json::from_str(&call.arguments).unwrap_or(json!({}));
                let part = json!({
                    "functionCall": {
                        "id": call.call_id,
                        "name": call.tool_name,
                        "args": args,
                    }
                });
                let sig = pending_signature.take();
                model_parts.push(with_thought_signature(part, sig.as_deref()));
            }
            ModelMessage::User { text } => {
                flush_model(&mut contents, &mut model_parts, &mut pending_signature);
                contents.push(json!({ "role": "user", "parts": [{ "text": text }] }));
            }
            ModelMessage::ToolResult {
                call_id,
                text,
                images,
            } => {
                flush_model(&mut contents, &mut model_parts, &mut pending_signature);
                contents.push(build_tool_result_content(
                    &call_names,
                    call_id,
                    text,
                    images,
                    capabilities,
                ));
            }
        }
    }
    flush_model(&mut contents, &mut model_parts, &mut pending_signature);
    contents
}

fn extract_parts(
    parts: &[Value],
    text_parts: &mut Vec<String>,
    tool_calls: &mut Vec<ToolCall>,
    reasoning: &mut Vec<ReasoningBlock>,
    events: &dyn Fn(ModelStreamEvent),
) {
    for part in parts {
        let is_thought = part
            .get("thought")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let signature = part
            .get("thoughtSignature")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if is_thought {
            let text = part.get("text").and_then(Value::as_str).map(str::to_owned);
            if let Some(delta) = &text
                && !delta.is_empty()
            {
                events(ModelStreamEvent::ThinkingDelta(delta.clone()));
            }
            if text.is_some() || signature.is_some() {
                reasoning.push(ReasoningBlock {
                    format: "gemini".to_owned(),
                    kind: "thought".to_owned(),
                    text,
                    signature,
                    data: None,
                    id: None,
                    source_model: None,
                    tool_call_ids: Vec::new(),
                });
            }
            continue;
        }
        if let Some(sig) = signature {
            reasoning.push(ReasoningBlock {
                format: "gemini".to_owned(),
                kind: "thought_signature".to_owned(),
                text: None,
                signature: Some(sig),
                data: None,
                id: None,
                source_model: None,
                tool_call_ids: Vec::new(),
            });
        }
        if let Some(text) = part.get("text").and_then(Value::as_str)
            && !text.is_empty()
        {
            text_parts.push(text.to_owned());
            events(ModelStreamEvent::TextDelta(text.to_owned()));
        }
        if let Some(call) = part.get("functionCall")
            && let Some(name) = call.get("name").and_then(Value::as_str)
        {
            let index = tool_calls.len();
            let call_id = call
                .get("id")
                .and_then(Value::as_str)
                .map_or_else(|| format!("gemini-call-{index}"), str::to_owned);
            let arguments = call
                .get("args")
                .map_or_else(|| "{}".to_owned(), |args| args.to_string());
            events(ModelStreamEvent::ToolCallDelta {
                index,
                call_id: Some(call_id.clone()),
                tool_name: Some(name.to_owned()),
                arguments_delta: arguments.clone(),
            });
            tool_calls.push(ToolCall {
                call_id,
                tool_name: name.to_owned(),
                arguments,
            });
        }
    }
}

fn parse_finish_reason(reason: &str, has_tool_calls: bool) -> FinishReason {
    match reason {
        "STOP" => {
            if has_tool_calls {
                FinishReason::ToolCalls
            } else {
                FinishReason::Stop
            }
        }
        "MAX_TOKENS" => FinishReason::Length,
        "SAFETY" | "RECITATION" | "PROHIBITED_CONTENT" | "BLOCKLIST" | "SPII" => {
            FinishReason::ContentFilter
        }
        other => FinishReason::Other(other.to_owned()),
    }
}

fn parse_usage(meta: &Value) -> Usage {
    let prompt = meta
        .get("promptTokenCount")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_read = meta
        .get("cachedContentTokenCount")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output = meta
        .get("candidatesTokenCount")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let reasoning = meta.get("thoughtsTokenCount").and_then(Value::as_u64);
    Usage {
        uncached_input: prompt.saturating_sub(cache_read),
        cache_read,
        cache_write: 0,
        output,
        reasoning,
    }
}
