use rust_i18n::t;
use serde_json::Value;

use crate::provider::{
    FinishReason, ModelResponse, ModelStreamEvent, ProviderError, ReasoningBlock, ToolCall, Usage,
    formats::format::StreamDecoder, http::SseEvent,
};

pub(super) struct MessagesStreamDecoder {
    provider: String,
    format_name: &'static str,
    blocks: Vec<Block>,
    input_usage: Usage,
    output_tokens: u64,
    finish_reason: Option<FinishReason>,
    tool_call_count: usize,
}

impl MessagesStreamDecoder {
    pub(super) fn new(provider: &str, format_name: &'static str) -> Self {
        Self {
            provider: provider.to_owned(),
            format_name,
            blocks: Vec::new(),
            input_usage: Usage::default(),
            output_tokens: 0,
            finish_reason: None,
            tool_call_count: 0,
        }
    }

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
        let cut_block = (self.finish_reason == Some(FinishReason::Length))
            .then(|| self.blocks.len().saturating_sub(1));
        for (index, block) in self.blocks.into_iter().enumerate() {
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
                    arguments: if json.is_empty() && cut_block != Some(index) {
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
        "max_tokens" | "model_context_window_exceeded" => FinishReason::Length,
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
