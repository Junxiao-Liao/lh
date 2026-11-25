use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};

use super::format::{WireFormat, cancelled, join_base, selected_level};
use crate::provider::{
    FinishReason, ModelCapabilities, ModelRequest, ModelResponse, ModelStreamEvent, ProviderError,
    ReasoningBlock, ResponseFormat, ThinkingStyle, ToolCall, Usage,
    http::{HttpRequest, SseStream},
};

pub struct ChatCompletions;

impl WireFormat for ChatCompletions {
    fn name(&self) -> &'static str {
        "chat-completions"
    }

    fn endpoint(&self, base_url: &str) -> String {
        join_base(base_url, "chat/completions")
    }

    fn build_request(
        &self,
        base_url: &str,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<HttpRequest, ProviderError> {
        let body = self.body(request, capabilities)?;
        Ok(HttpRequest::post(
            self.endpoint(base_url),
            "application/json",
            body.to_string(),
        ))
    }

    fn build_stream_request(
        &self,
        base_url: &str,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<HttpRequest, ProviderError> {
        let mut body = self.body(request, capabilities)?;
        body["stream"] = json!(true);
        body["stream_options"] = json!({ "include_usage": true });
        Ok(HttpRequest::post(
            self.endpoint(base_url),
            "application/json",
            body.to_string(),
        ))
    }

    fn uses_stream(&self) -> bool {
        false
    }

    fn parse_response(&self, provider: &str, body: &str) -> Result<ModelResponse, ProviderError> {
        let value: Value = serde_json::from_str(body)
            .map_err(|error| ProviderError::invalid_request(provider, error.to_string()))?;
        let choice = value
            .pointer("/choices/0")
            .ok_or_else(|| ProviderError::invalid_request(provider, "response has no choice"))?;
        let message = choice
            .get("message")
            .ok_or_else(|| ProviderError::invalid_request(provider, "response has no choice"))?;
        let text = message
            .get("content")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let mut reasoning = Vec::new();
        if let Some(thinking) = message
            .get("reasoning_content")
            .or_else(|| message.get("reasoning"))
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
        {
            reasoning.push(ReasoningBlock {
                format: self.name().to_owned(),
                kind: "reasoning".to_owned(),
                text: Some(thinking.to_owned()),
                signature: None,
                data: None,
                id: None,
            });
        }
        let tool_calls = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .map(|calls| calls.iter().filter_map(tool_call_json).collect())
            .unwrap_or_default();
        let finish_reason = choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .map(parse_finish_reason);
        let usage = value.get("usage").map(parse_usage);
        Ok(ModelResponse {
            text,
            tool_calls,
            usage,
            finish_reason,
            reasoning,
        })
    }

    fn parse_stream(
        &self,
        provider: &str,
        stream: &mut SseStream,
        events: &dyn Fn(ModelStreamEvent),
        cancel: &AtomicBool,
    ) -> Result<ModelResponse, ProviderError> {
        let mut text = String::new();
        let mut reasoning_text = String::new();
        let mut calls: Vec<PartialCall> = Vec::new();
        let mut usage = None;
        let mut finish_reason = None;
        while let Some(event) = stream.next_event() {
            cancelled(cancel, provider)?;
            let event =
                event.map_err(|error| ProviderError::network(provider, error.to_string()))?;
            if event.data == "[DONE]" {
                break;
            }
            let data: Value = serde_json::from_str(&event.data)
                .map_err(|error| ProviderError::invalid_request(provider, error.to_string()))?;
            if let Some(value) = data.get("usage").filter(|value| !value.is_null()) {
                let parsed = parse_usage(value);
                events(ModelStreamEvent::Usage(parsed));
                usage = Some(parsed);
            }
            if let Some(reason) = data
                .pointer("/choices/0/finish_reason")
                .and_then(Value::as_str)
            {
                finish_reason = Some(parse_finish_reason(reason));
            }
            let Some(delta) = data.pointer("/choices/0/delta") else {
                continue;
            };
            if let Some(thinking) = delta
                .get("reasoning_content")
                .or_else(|| delta.get("reasoning"))
                .and_then(Value::as_str)
                .filter(|part| !part.is_empty())
            {
                reasoning_text.push_str(thinking);
                events(ModelStreamEvent::ThinkingDelta(thinking.to_owned()));
            }
            if let Some(content) = delta.get("content").and_then(Value::as_str) {
                text.push_str(content);
                events(ModelStreamEvent::TextDelta(content.to_owned()));
            }
            if let Some(fragments) = delta.get("tool_calls").and_then(Value::as_array) {
                for fragment in fragments {
                    let index =
                        fragment.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    if calls.len() <= index {
                        calls.resize_with(index + 1, PartialCall::default);
                    }
                    let call = &mut calls[index];
                    let call_id = fragment
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    if let Some(id) = &call_id {
                        call.id = id.clone();
                    }
                    let tool_name = fragment
                        .pointer("/function/name")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    if let Some(name) = &tool_name {
                        call.name.push_str(name);
                    }
                    let arguments_delta = fragment
                        .pointer("/function/arguments")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    if !arguments_delta.is_empty() {
                        call.arguments.push_str(&arguments_delta);
                    }
                    if call_id.is_some() || tool_name.is_some() || !arguments_delta.is_empty() {
                        events(ModelStreamEvent::ToolCallDelta {
                            index,
                            call_id,
                            tool_name,
                            arguments_delta,
                        });
                    }
                }
            }
        }
        let tool_calls = calls
            .into_iter()
            .filter(|call| !call.id.is_empty())
            .map(|call| ToolCall {
                call_id: call.id,
                tool_name: call.name,
                arguments: call.arguments,
            })
            .collect();
        let reasoning = if reasoning_text.is_empty() {
            Vec::new()
        } else {
            vec![ReasoningBlock {
                format: self.name().to_owned(),
                kind: "reasoning".to_owned(),
                text: Some(reasoning_text),
                signature: None,
                data: None,
                id: None,
            }]
        };
        Ok(ModelResponse {
            text: if text.is_empty() { None } else { Some(text) },
            tool_calls,
            usage,
            finish_reason,
            reasoning,
        })
    }
}

impl ChatCompletions {
    fn body(
        &self,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<Value, ProviderError> {
        let mut messages: Vec<Value> = request
            .system
            .iter()
            .map(|section| json!({ "role": "system", "content": section }))
            .collect();
        messages.extend(
            request
                .messages
                .iter()
                .filter_map(|message| message_json(message, capabilities)),
        );
        let mut body = json!({ "model": request.model, "messages": messages });
        if let Some(max_output_tokens) = request.max_output_tokens {
            body["max_tokens"] = json!(max_output_tokens);
        }
        if let Some(temperature) = request.temperature {
            body["temperature"] = json!(temperature);
        }
        if let Some(response_format) = &request.response_format {
            body["response_format"] = match response_format {
                ResponseFormat::JsonObject => json!({ "type": "json_object" }),
                ResponseFormat::JsonSchema {
                    name,
                    schema,
                    strict,
                } => json!({
                    "type": "json_schema",
                    "json_schema": {
                        "name": name,
                        "schema": schema,
                        "strict": strict,
                    },
                }),
            };
        }
        if !request.tools.is_empty() {
            let tools: Vec<Value> = request
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": tool.name,
                            "description": tool.description,
                            "parameters": tool.input_schema,
                        }
                    })
                })
                .collect();
            body["tools"] = Value::Array(tools);
            body["tool_choice"] = json!("auto");
        }
        if let Some(level) = selected_level(self.name(), request, capabilities)? {
            match capabilities.thinking_style {
                Some(ThinkingStyle::Budget) => {
                    return Err(ProviderError::invalid_request(
                        self.name(),
                        "chat-completions does not express a thinking token budget",
                    ));
                }
                _ => body["reasoning_effort"] = json!(level),
            }
        }
        Ok(body)
    }
}

fn parse_finish_reason(reason: &str) -> FinishReason {
    match reason {
        "stop" => FinishReason::Stop,
        "length" => FinishReason::Length,
        "tool_calls" | "function_call" => FinishReason::ToolCalls,
        "content_filter" => FinishReason::ContentFilter,
        other => FinishReason::Other(other.to_owned()),
    }
}

#[derive(Default)]
struct PartialCall {
    id: String,
    name: String,
    arguments: String,
}

fn message_json(
    message: &crate::provider::ModelMessage,
    capabilities: &crate::provider::ModelCapabilities,
) -> Option<Value> {
    use crate::provider::ModelMessage::*;
    match message {
        User { text } => Some(json!({ "role": "user", "content": text })),
        Assistant { text } => Some(json!({ "role": "assistant", "content": text })),
        AssistantReasoning { .. } => None,
        AssistantToolCall { call } => Some(json!({
            "role": "assistant",
            "content": Value::Null,
            "tool_calls": [{
                "id": call.call_id,
                "type": "function",
                "function": { "name": call.tool_name, "arguments": call.arguments },
            }],
        })),
        ToolResult {
            call_id,
            text,
            images,
        } => {
            if images.is_empty() {
                return Some(json!({ "role": "tool", "tool_call_id": call_id, "content": text }));
            }
            if !super::format::vision_enabled(capabilities) {
                let noted = format!("{text}\n\n{}", super::format::image_note());
                return Some(json!({ "role": "tool", "tool_call_id": call_id, "content": noted }));
            }
            let mut parts = vec![json!({ "type": "text", "text": text })];
            for image in images {
                parts.push(json!({
                    "type": "image_url",
                    "image_url": { "url": super::format::data_url(image) },
                }));
            }
            Some(json!({ "role": "tool", "tool_call_id": call_id, "content": parts }))
        }
    }
}

fn tool_call_json(value: &Value) -> Option<ToolCall> {
    Some(ToolCall {
        call_id: value.get("id")?.as_str()?.to_owned(),
        tool_name: value.pointer("/function/name")?.as_str()?.to_owned(),
        arguments: value
            .pointer("/function/arguments")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    })
}

fn parse_usage(usage: &Value) -> Usage {
    let prompt = usage
        .get("prompt_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output = usage
        .get("completion_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_read = usage
        .pointer("/prompt_tokens_details/cached_tokens")
        .and_then(Value::as_u64)
        .or_else(|| usage.get("prompt_cache_hit_tokens").and_then(Value::as_u64))
        .unwrap_or(0);
    let cache_write = usage
        .pointer("/prompt_tokens_details/cache_write_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let reasoning = usage
        .pointer("/completion_tokens_details/reasoning_tokens")
        .and_then(Value::as_u64);
    Usage {
        uncached_input: prompt.saturating_sub(cache_read + cache_write),
        cache_read,
        cache_write,
        output,
        reasoning,
    }
}
