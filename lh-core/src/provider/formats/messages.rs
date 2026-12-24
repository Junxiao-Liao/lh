use rust_i18n::t;
use serde_json::{Map, Value, json};

use super::format::{StreamDecoder, WireFormat, join_base, selected_level};
use crate::provider::{
    FinishReason, ModelCapabilities, ModelMessage, ModelRequest, ModelResponse, ModelStreamEvent,
    ProviderError, ReasoningBlock, ResponseFormat, ThinkingStyle, ToolCall, Usage,
    http::{HttpRequest, SseEvent},
};

const ANTHROPIC_VERSION: &str = "2023-06-01";
const DEFAULT_MAX_TOKENS: u64 = 8192;

pub(crate) struct Messages;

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
        let messages = build_messages(&request.messages, capabilities);
        let level = selected_level(self.name(), request, capabilities)?;
        let mut max_tokens = request.max_output_tokens.unwrap_or(DEFAULT_MAX_TOKENS);
        let mut body = Map::new();
        body.insert("model".to_owned(), json!(request.model));
        body.insert("messages".to_owned(), Value::Array(messages));
        if !request.system.is_empty() {
            body.insert("system".to_owned(), json!(request.system.join("\n\n")));
        }
        let mut output_config = Map::new();
        if let Some(level) = &level {
            match capabilities.thinking_style {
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
                    max_tokens = max_tokens.max(budget + 4096);
                    body.insert(
                        "thinking".to_owned(),
                        json!({ "type": "enabled", "budget_tokens": budget }),
                    );
                }
                _ => {
                    body.insert("thinking".to_owned(), json!({ "type": "adaptive" }));
                    output_config.insert("effort".to_owned(), json!(level));
                }
            }
        }
        if let Some(temperature) = request.temperature
            && level.is_none()
        {
            body.insert("temperature".to_owned(), json!(temperature));
        }
        if let Some(response_format) = &request.response_format {
            let format = match response_format {
                ResponseFormat::JsonObject => json!({
                    "type": "json_schema",
                    "schema": { "type": "object" },
                }),
                ResponseFormat::JsonSchema { schema, .. } => json!({
                    "type": "json_schema",
                    "schema": schema,
                }),
            };
            output_config.insert("format".to_owned(), format);
        }
        if !output_config.is_empty() {
            body.insert("output_config".to_owned(), Value::Object(output_config));
        }
        body.insert("max_tokens".to_owned(), json!(max_tokens));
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
            body.insert("tools".to_owned(), Value::Array(tools));
            body.insert("tool_choice".to_owned(), json!({ "type": "auto" }));
        }
        Ok(HttpRequest::post(
            self.endpoint(base_url),
            "application/json",
            Value::Object(body).to_string(),
        )
        .with_header("anthropic-version", ANTHROPIC_VERSION))
    }

    fn uses_stream(&self) -> bool {
        true
    }

    fn parse_response(&self, provider: &str, _body: &str) -> Result<ModelResponse, ProviderError> {
        Err(ProviderError::invalid_request(
            provider,
            t!(
                crate::provider::strings::FORMAT_IS_STREAMED,
                format = self.name()
            )
            .as_ref(),
        ))
    }

    fn new_stream_decoder(&self, provider: &str) -> Box<dyn StreamDecoder> {
        Box::new(MessagesStreamDecoder {
            provider: provider.to_owned(),
            format_name: self.name(),
            blocks: Vec::new(),
            input_usage: Usage::default(),
            output_tokens: 0,
            finish_reason: None,
            tool_call_count: 0,
        })
    }
}

struct MessagesStreamDecoder {
    provider: String,
    format_name: &'static str,
    blocks: Vec<Block>,
    input_usage: Usage,
    output_tokens: u64,
    finish_reason: Option<FinishReason>,
    tool_call_count: usize,
}

impl MessagesStreamDecoder {
    fn on_content_block_start(&mut self, block: &Value, events: &dyn Fn(ModelStreamEvent)) {
        let next = match block.get("type").and_then(Value::as_str) {
            Some("tool_use") => {
                let id = str_field(block, "id");
                let name = str_field(block, "name");
                let tool_index = self.tool_call_count;
                self.tool_call_count += 1;
                events(ModelStreamEvent::ToolCallDelta {
                    index: tool_index,
                    call_id: Some(id.clone()),
                    tool_name: Some(name.clone()),
                    arguments_delta: String::new(),
                });
                Block::ToolUse {
                    tool_index,
                    id,
                    name,
                    json: String::new(),
                }
            }
            Some("thinking") => Block::Thinking {
                text: str_field(block, "thinking"),
                signature: str_field(block, "signature"),
            },
            Some("redacted_thinking") => Block::RedactedThinking {
                data: str_field(block, "data"),
            },
            _ => Block::Text(String::new()),
        };
        self.blocks.push(next);
    }

    fn on_content_block_delta(
        &mut self,
        index: usize,
        delta: &Value,
        events: &dyn Fn(ModelStreamEvent),
    ) {
        let Some(block) = self.blocks.get_mut(index) else {
            return;
        };
        match block {
            Block::Text(text) => {
                if let Some(part) = delta.get("text").and_then(Value::as_str) {
                    text.push_str(part);
                    events(ModelStreamEvent::TextDelta(part.to_owned()));
                }
            }
            Block::Thinking { text, signature } => {
                if let Some(part) = delta.get("thinking").and_then(Value::as_str) {
                    text.push_str(part);
                    events(ModelStreamEvent::ThinkingDelta(part.to_owned()));
                }
                if let Some(sig) = delta.get("signature").and_then(Value::as_str) {
                    signature.push_str(sig);
                }
            }
            Block::RedactedThinking { .. } => {}
            Block::ToolUse {
                tool_index, json, ..
            } => {
                if let Some(part) = delta.get("partial_json").and_then(Value::as_str) {
                    json.push_str(part);
                    events(ModelStreamEvent::ToolCallDelta {
                        index: *tool_index,
                        call_id: None,
                        tool_name: None,
                        arguments_delta: part.to_owned(),
                    });
                }
            }
        }
    }
}

impl StreamDecoder for MessagesStreamDecoder {
    fn on_event(
        &mut self,
        event: &SseEvent,
        events: &dyn Fn(ModelStreamEvent),
    ) -> Result<bool, ProviderError> {
        let data: Value = serde_json::from_str(&event.data)
            .map_err(|error| ProviderError::invalid_request(&self.provider, error.to_string()))?;
        let kind = event
            .event
            .as_deref()
            .or_else(|| data.get("type").and_then(Value::as_str));
        match kind {
            Some("message_start") => {
                if let Some(usage) = data.pointer("/message/usage") {
                    self.input_usage = parse_input_usage(usage);
                    events(ModelStreamEvent::Usage(self.input_usage));
                }
            }
            Some("content_block_start") => {
                if let Some(block) = data.get("content_block") {
                    self.on_content_block_start(block, events);
                }
            }
            Some("content_block_delta") => {
                if let Some(delta) = data.get("delta") {
                    let index = data.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    self.on_content_block_delta(index, delta, events);
                }
            }
            Some("message_delta") => {
                if let Some(reason) = data.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    self.finish_reason = Some(parse_stop_reason(reason));
                }
                if let Some(output) = data.pointer("/usage/output_tokens").and_then(Value::as_u64) {
                    self.output_tokens = output;
                    events(ModelStreamEvent::Usage(Usage {
                        output: self.output_tokens,
                        ..self.input_usage
                    }));
                }
            }
            Some("message_stop") => return Ok(true),
            Some("error") => {
                let detail = data
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .map_or_else(
                        || t!(crate::provider::strings::STREAM_ERROR).to_string(),
                        str::to_owned,
                    );
                return Err(ProviderError::outage(&self.provider, detail));
            }
            _ => {}
        }
        Ok(false)
    }

    fn finish(self: Box<Self>) -> Result<ModelResponse, ProviderError> {
        let mut text_parts = Vec::new();
        let mut tool_calls = Vec::new();
        let mut reasoning = Vec::new();
        for block in self.blocks {
            match block {
                Block::Text(text) if !text.is_empty() => text_parts.push(text),
                Block::Thinking { text, signature }
                    if !text.is_empty() || !signature.is_empty() =>
                {
                    reasoning.push(ReasoningBlock {
                        format: self.format_name.to_owned(),
                        kind: "thinking".to_owned(),
                        text: Some(text),
                        signature: (!signature.is_empty()).then_some(signature),
                        data: None,
                        id: None,
                        source_model: None,
                        tool_call_ids: Vec::new(),
                    });
                }
                Block::RedactedThinking { data } if !data.is_empty() => {
                    reasoning.push(ReasoningBlock {
                        format: self.format_name.to_owned(),
                        kind: "redacted_thinking".to_owned(),
                        text: None,
                        signature: None,
                        data: Some(data),
                        id: None,
                        source_model: None,
                        tool_call_ids: Vec::new(),
                    });
                }
                Block::ToolUse { id, name, json, .. } => tool_calls.push(ToolCall {
                    call_id: id,
                    tool_name: name,
                    arguments: if json.is_empty() {
                        "{}".to_owned()
                    } else {
                        json
                    },
                }),
                Block::Text(_) | Block::Thinking { .. } | Block::RedactedThinking { .. } => {}
            }
        }
        let usage = Usage {
            output: self.output_tokens,
            ..self.input_usage
        };
        Ok(ModelResponse {
            text: if text_parts.is_empty() {
                None
            } else {
                Some(text_parts.concat())
            },
            tool_calls,
            usage: Some(usage),
            finish_reason: self.finish_reason,
            reasoning,
            protocol: None,
            thinking_level: None,
        })
    }
}

fn str_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

fn parse_stop_reason(reason: &str) -> FinishReason {
    match reason {
        "end_turn" | "stop_sequence" => FinishReason::Stop,
        "max_tokens" => FinishReason::Length,
        "tool_use" => FinishReason::ToolCalls,
        "refusal" => FinishReason::ContentFilter,
        other => FinishReason::Other(other.to_owned()),
    }
}

enum Block {
    Text(String),
    Thinking {
        text: String,
        signature: String,
    },
    RedactedThinking {
        data: String,
    },
    ToolUse {
        tool_index: usize,
        id: String,
        name: String,
        json: String,
    },
}

fn build_messages(messages: &[ModelMessage], capabilities: &ModelCapabilities) -> Vec<Value> {
    let mut output: Vec<Value> = Vec::new();
    let mut assistant_content: Vec<Value> = Vec::new();
    let flush_assistant = |output: &mut Vec<Value>, assistant_content: &mut Vec<Value>| {
        if !assistant_content.is_empty() {
            let content = std::mem::take(assistant_content);
            output.push(json!({ "role": "assistant", "content": content }));
        }
    };
    for message in messages {
        match message {
            ModelMessage::AssistantReasoning { blocks } => {
                for block in blocks {
                    if block.format != "messages" {
                        continue;
                    }
                    match block.kind.as_str() {
                        "thinking" => {
                            let mut entry = Map::new();
                            entry.insert("type".to_owned(), json!("thinking"));
                            entry.insert(
                                "thinking".to_owned(),
                                json!(block.text.as_deref().unwrap_or("")),
                            );
                            if let Some(signature) = &block.signature {
                                entry.insert("signature".to_owned(), json!(signature));
                            }
                            assistant_content.push(Value::Object(entry));
                        }
                        "redacted_thinking" => {
                            if let Some(data) = &block.data {
                                assistant_content.push(json!({
                                    "type": "redacted_thinking",
                                    "data": data,
                                }));
                            }
                        }
                        _ => {}
                    }
                }
            }
            ModelMessage::Assistant { text } => {
                assistant_content.push(json!({ "type": "text", "text": text }));
            }
            ModelMessage::AssistantToolCall { call } => {
                let input: Value = serde_json::from_str(&call.arguments).unwrap_or(json!({}));
                assistant_content.push(json!({
                    "type": "tool_use",
                    "id": call.call_id,
                    "name": call.tool_name,
                    "input": input,
                }));
            }
            ModelMessage::User { text } => {
                flush_assistant(&mut output, &mut assistant_content);
                output
                    .push(json!({ "role": "user", "content": [{ "type": "text", "text": text }] }));
            }
            ModelMessage::ToolResult {
                call_id,
                text,
                images,
            } => {
                flush_assistant(&mut output, &mut assistant_content);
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
                output.push(json!({
                    "role": "user",
                    "content": [{ "type": "tool_result", "tool_use_id": call_id, "content": content }],
                }));
            }
        }
    }
    flush_assistant(&mut output, &mut assistant_content);
    output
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
