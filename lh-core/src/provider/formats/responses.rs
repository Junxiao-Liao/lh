//! The responses wire shape: OpenAI's responses API. Streamed; assistant tool
//! calls are `function_call` items and results are `function_call_output` items
//! linked by call id. The subscription route requires `store:false, stream:true`.

use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};

use super::format::{WireFormat, cancelled, join_base, selected_level};
use crate::provider::{
    ModelCapabilities, ModelMessage, ModelRequest, ModelResponse, ModelStreamEvent, ProviderError,
    ThinkingStyle, ToolCall, Usage,
    http::{HttpRequest, SseStream},
};

pub struct Responses;

impl WireFormat for Responses {
    fn name(&self) -> &'static str {
        "responses"
    }

    fn endpoint(&self, base_url: &str) -> String {
        join_base(base_url, "responses")
    }

    fn build_request(
        &self,
        base_url: &str,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<HttpRequest, ProviderError> {
        let input: Vec<Value> = request
            .messages
            .iter()
            .flat_map(|message| item_json(message, capabilities))
            .collect();
        let mut body = json!({
            "model": request.model,
            "input": input,
            "store": false,
            "stream": true,
        });
        if !request.system.is_empty() {
            body["instructions"] = json!(request.system.join("\n\n"));
        }
        if !request.tools.is_empty() {
            let tools: Vec<Value> = request
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "type": "function",
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.input_schema,
                    })
                })
                .collect();
            body["tools"] = Value::Array(tools);
        }
        if let Some(level) = selected_level(self.name(), request, capabilities)? {
            match capabilities.thinking_style {
                Some(ThinkingStyle::Budget) => {
                    return Err(ProviderError::invalid_request(
                        self.name(),
                        "responses does not express a thinking token budget",
                    ));
                }
                _ => body["reasoning"] = json!({ "effort": level }),
            }
        }
        Ok(HttpRequest::post(
            self.endpoint(base_url),
            "application/json",
            body.to_string(),
        ))
    }

    fn uses_stream(&self) -> bool {
        true
    }

    fn parse_response(&self, provider: &str, _body: &str) -> Result<ModelResponse, ProviderError> {
        Err(ProviderError::invalid_request(
            provider,
            "responses is streamed",
        ))
    }

    fn parse_stream(
        &self,
        provider: &str,
        stream: &mut SseStream,
        events: &dyn Fn(ModelStreamEvent),
        cancel: &AtomicBool,
    ) -> Result<ModelResponse, ProviderError> {
        let mut text_parts: Vec<String> = Vec::new();
        let mut tool_calls: Vec<ToolCall> = Vec::new();
        let mut usage = None;
        while let Some(event) = stream.next_event() {
            cancelled(cancel, provider)?;
            let event =
                event.map_err(|error| ProviderError::network(provider, error.to_string()))?;
            let data: Value = serde_json::from_str(&event.data)
                .map_err(|error| ProviderError::invalid_request(provider, error.to_string()))?;
            let kind = event
                .event
                .as_deref()
                .or_else(|| data.get("type").and_then(Value::as_str));
            match kind {
                Some("response.output_text.delta") => {
                    if let Some(delta) = data.get("delta").and_then(Value::as_str) {
                        events(ModelStreamEvent::TextDelta(delta.to_owned()));
                    }
                }
                Some("response.output_item.done") => {
                    let item = &data["item"];
                    match item.get("type").and_then(Value::as_str) {
                        Some("message") => {
                            if let Some(content) = item.get("content").and_then(Value::as_array) {
                                for part in content {
                                    if part.get("type").and_then(Value::as_str)
                                        == Some("output_text")
                                        && let Some(text) = part.get("text").and_then(Value::as_str)
                                    {
                                        text_parts.push(text.to_owned());
                                    }
                                }
                            }
                        }
                        Some("function_call") => {
                            if let Some(call) = function_call(item) {
                                tool_calls.push(call);
                            }
                        }
                        _ => {}
                    }
                }
                Some("response.completed") | Some("response.incomplete") => {
                    usage = data.pointer("/response/usage").map(parse_usage);
                    if let Some(usage) = usage {
                        events(ModelStreamEvent::Usage(usage));
                    }
                    break;
                }
                Some("response.failed") => {
                    let detail = data
                        .pointer("/response/error/message")
                        .and_then(Value::as_str)
                        .unwrap_or("response failed");
                    return Err(ProviderError::outage(provider, detail));
                }
                _ => {}
            }
        }
        let text = if text_parts.is_empty() {
            None
        } else {
            Some(text_parts.concat())
        };
        Ok(ModelResponse {
            text,
            tool_calls,
            usage,
        })
    }
}

fn item_json(message: &ModelMessage, capabilities: &ModelCapabilities) -> Vec<Value> {
    match message {
        ModelMessage::User { text } => {
            vec![
                json!({ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": text }] }),
            ]
        }
        ModelMessage::Assistant { text } => {
            vec![
                json!({ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": text }] }),
            ]
        }
        ModelMessage::AssistantToolCall { call } => vec![json!({
            "type": "function_call",
            "call_id": call.call_id,
            "name": call.tool_name,
            "arguments": call.arguments,
        })],
        ModelMessage::ToolResult {
            call_id,
            text,
            images,
        } => {
            if images.is_empty() {
                return vec![
                    json!({ "type": "function_call_output", "call_id": call_id, "output": text }),
                ];
            }
            if !super::format::vision_enabled(capabilities) {
                let noted = format!("{text}\n\n{}", super::format::image_note());
                return vec![
                    json!({ "type": "function_call_output", "call_id": call_id, "output": noted }),
                ];
            }
            let mut content = vec![
                json!({ "type": "input_text", "text": format!("Image from tool result {call_id}:") }),
            ];
            for image in images {
                content.push(
                    json!({ "type": "input_image", "image_url": super::format::data_url(image) }),
                );
            }
            vec![
                json!({ "type": "function_call_output", "call_id": call_id, "output": text }),
                json!({ "type": "message", "role": "user", "content": content }),
            ]
        }
    }
}

fn function_call(item: &Value) -> Option<ToolCall> {
    Some(ToolCall {
        call_id: item.get("call_id")?.as_str()?.to_owned(),
        tool_name: item.get("name")?.as_str()?.to_owned(),
        arguments: item
            .get("arguments")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    })
}

fn parse_usage(usage: &Value) -> Usage {
    let input = usage
        .get("input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output = usage
        .get("output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_read = usage
        .pointer("/input_tokens_details/cached_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_write = usage
        .pointer("/input_tokens_details/cache_write_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let reasoning = usage
        .pointer("/output_tokens_details/reasoning_tokens")
        .and_then(Value::as_u64);
    Usage {
        uncached_input: input.saturating_sub(cache_read + cache_write),
        cache_read,
        cache_write,
        output,
        reasoning,
    }
}
