//! The messages wire shape: Anthropic's messages API. Streamed; assistant tool
//! calls are `tool_use` content blocks and results are `tool_result` blocks in a
//! user message, linked by tool use id. Thinking is adaptive effort on current
//! models or a legacy token budget, per the catalog-declared style.

use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};

use super::format::{WireFormat, cancelled, join_base, selected_level};
use crate::provider::{
    ModelCapabilities, ModelMessage, ModelRequest, ModelResponse, ModelStreamEvent, ProviderError,
    ThinkingStyle, ToolCall, Usage,
    http::{HttpRequest, SseStream},
};

const ANTHROPIC_VERSION: &str = "2023-06-01";
const DEFAULT_MAX_TOKENS: u64 = 8192;

pub struct Messages;

impl WireFormat for Messages {
    fn name(&self) -> &'static str {
        "messages"
    }

    fn endpoint(&self, base_url: &str) -> String {
        join_base(base_url, "messages")
    }

    fn build_request(
        &self,
        base_url: &str,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<HttpRequest, ProviderError> {
        let messages: Vec<Value> = request
            .messages
            .iter()
            .map(|message| message_json(message, capabilities))
            .collect();
        let level = selected_level(self.name(), request, capabilities)?;
        let mut max_tokens = DEFAULT_MAX_TOKENS;
        let mut body = json!({ "model": request.model, "messages": messages });
        if !request.system.is_empty() {
            body["system"] = json!(request.system.join("\n\n"));
        }
        if let Some(level) = &level {
            match capabilities.thinking_style {
                Some(ThinkingStyle::Budget) => {
                    let budget: u64 = level.parse().map_err(|_| {
                        ProviderError::invalid_request(
                            self.name(),
                            format!("thinking budget {level} is not a token count"),
                        )
                    })?;
                    max_tokens = max_tokens.max(budget + 4096);
                    body["thinking"] = json!({ "type": "enabled", "budget_tokens": budget });
                }
                _ => {
                    body["thinking"] = json!({ "type": "adaptive" });
                    body["output_config"] = json!({ "effort": level });
                }
            }
        }
        body["max_tokens"] = json!(max_tokens);
        if !request.tools.is_empty() {
            let tools: Vec<Value> = request
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "name": tool.name,
                        "description": tool.description,
                        "input_schema": tool.input_schema,
                    })
                })
                .collect();
            body["tools"] = Value::Array(tools);
            body["tool_choice"] = json!({ "type": "auto" });
        }
        Ok(HttpRequest::post(
            self.endpoint(base_url),
            "application/json",
            body.to_string(),
        )
        .with_header("anthropic-version", ANTHROPIC_VERSION))
    }

    fn uses_stream(&self) -> bool {
        true
    }

    fn parse_response(&self, provider: &str, _body: &str) -> Result<ModelResponse, ProviderError> {
        Err(ProviderError::invalid_request(
            provider,
            "messages is streamed",
        ))
    }

    fn parse_stream(
        &self,
        provider: &str,
        stream: &mut SseStream,
        events: &dyn Fn(ModelStreamEvent),
        cancel: &AtomicBool,
    ) -> Result<ModelResponse, ProviderError> {
        let mut blocks: Vec<Block> = Vec::new();
        let mut input_usage = Usage::default();
        let mut output_tokens = 0u64;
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
                Some("message_start") => {
                    if let Some(usage) = data.pointer("/message/usage") {
                        input_usage = parse_input_usage(usage);
                        events(ModelStreamEvent::Usage(input_usage));
                    }
                }
                Some("content_block_start") => {
                    let block = &data["content_block"];
                    blocks.push(match block.get("type").and_then(Value::as_str) {
                        Some("tool_use") => Block::ToolUse {
                            id: block
                                .get("id")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                            name: block
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                            json: String::new(),
                        },
                        _ => Block::Text(String::new()),
                    });
                }
                Some("content_block_delta") => {
                    let index = data.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let delta = &data["delta"];
                    if let Some(block) = blocks.get_mut(index) {
                        match block {
                            Block::Text(text) => {
                                if let Some(part) = delta.get("text").and_then(Value::as_str) {
                                    text.push_str(part);
                                    events(ModelStreamEvent::TextDelta(part.to_owned()));
                                }
                            }
                            Block::ToolUse { json, .. } => {
                                if let Some(part) =
                                    delta.get("partial_json").and_then(Value::as_str)
                                {
                                    json.push_str(part);
                                }
                            }
                        }
                    }
                }
                Some("message_delta") => {
                    if let Some(output) =
                        data.pointer("/usage/output_tokens").and_then(Value::as_u64)
                    {
                        output_tokens = output;
                        events(ModelStreamEvent::Usage(Usage {
                            output: output_tokens,
                            ..input_usage
                        }));
                    }
                }
                Some("message_stop") => break,
                Some("error") => {
                    let detail = data
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .unwrap_or("stream error");
                    return Err(ProviderError::outage(provider, detail));
                }
                _ => {}
            }
        }
        let mut text_parts = Vec::new();
        let mut tool_calls = Vec::new();
        for block in blocks {
            match block {
                Block::Text(text) if !text.is_empty() => text_parts.push(text),
                Block::ToolUse { id, name, json } => tool_calls.push(ToolCall {
                    call_id: id,
                    tool_name: name,
                    arguments: if json.is_empty() {
                        "{}".to_owned()
                    } else {
                        json
                    },
                }),
                _ => {}
            }
        }
        let usage = Usage {
            output: output_tokens,
            ..input_usage
        };
        Ok(ModelResponse {
            text: if text_parts.is_empty() {
                None
            } else {
                Some(text_parts.concat())
            },
            tool_calls,
            usage: Some(usage),
        })
    }
}

enum Block {
    Text(String),
    ToolUse {
        id: String,
        name: String,
        json: String,
    },
}

fn message_json(message: &ModelMessage, capabilities: &ModelCapabilities) -> Value {
    match message {
        ModelMessage::User { text } => {
            json!({ "role": "user", "content": [{ "type": "text", "text": text }] })
        }
        ModelMessage::Assistant { text } => {
            json!({ "role": "assistant", "content": [{ "type": "text", "text": text }] })
        }
        ModelMessage::AssistantToolCall { call } => {
            let input: Value = serde_json::from_str(&call.arguments).unwrap_or(json!({}));
            json!({ "role": "assistant", "content": [{ "type": "tool_use", "id": call.call_id, "name": call.tool_name, "input": input }] })
        }
        ModelMessage::ToolResult {
            call_id,
            text,
            images,
        } => {
            let content = if images.is_empty() {
                json!(text)
            } else if !super::format::vision_enabled(capabilities) {
                json!(format!("{text}\n\n{}", super::format::image_note()))
            } else {
                let mut parts = vec![json!({ "type": "text", "text": text })];
                for image in images {
                    parts.push(json!({
                        "type": "image",
                        "source": {
                            "type": "base64",
                            "media_type": image.mime,
                            "data": base64::Engine::encode(
                                &base64::engine::general_purpose::STANDARD,
                                &image.bytes,
                            ),
                        },
                    }));
                }
                Value::Array(parts)
            };
            json!({ "role": "user", "content": [{ "type": "tool_result", "tool_use_id": call_id, "content": content }] })
        }
    }
}

fn parse_input_usage(usage: &Value) -> Usage {
    Usage {
        uncached_input: usage
            .get("input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        cache_read: usage
            .get("cache_read_input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        cache_write: usage
            .get("cache_creation_input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output: 0,
        reasoning: None,
    }
}
