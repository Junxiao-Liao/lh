use std::collections::HashMap;

use serde_json::{Value, json};

use super::format::{StreamDecoder, WireFormat, join_base, selected_level};
use crate::provider::{
    FinishReason, ModelCapabilities, ModelMessage, ModelRequest, ModelResponse, ModelStreamEvent,
    ProviderError, ReasoningBlock, ResponseFormat, ThinkingStyle, ToolCall, Usage,
    http::{HttpRequest, SseEvent},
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
        if let Some(max_output_tokens) = request.max_output_tokens {
            body["max_output_tokens"] = json!(max_output_tokens);
        }
        if let Some(temperature) = request.temperature {
            body["temperature"] = json!(temperature);
        }
        if let Some(response_format) = &request.response_format {
            body["text"] = match response_format {
                ResponseFormat::JsonObject => json!({ "format": { "type": "json_object" } }),
                ResponseFormat::JsonSchema {
                    name,
                    schema,
                    strict,
                } => json!({
                    "format": {
                        "type": "json_schema",
                        "name": name,
                        "schema": schema,
                        "strict": strict,
                    }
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
                _ => {
                    body["reasoning"] = json!({ "effort": level });
                    body["include"] = json!(["reasoning.encrypted_content"]);
                }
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

    fn new_stream_decoder(&self, provider: &str) -> Box<dyn StreamDecoder> {
        Box::new(ResponsesStreamDecoder {
            provider: provider.to_owned(),
            format_name: self.name(),
            text_parts: Vec::new(),
            tool_calls: Vec::new(),
            reasoning: Vec::new(),
            usage: None,
            finish_reason: None,
            next_call_index: 0,
            item_call_indices: HashMap::new(),
        })
    }
}

struct ResponsesStreamDecoder {
    provider: String,
    format_name: &'static str,
    text_parts: Vec<String>,
    tool_calls: Vec<ToolCall>,
    reasoning: Vec<ReasoningBlock>,
    usage: Option<Usage>,
    finish_reason: Option<FinishReason>,
    next_call_index: usize,
    item_call_indices: HashMap<String, usize>,
}

impl StreamDecoder for ResponsesStreamDecoder {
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
            Some("response.output_text.delta") => {
                if let Some(delta) = data.get("delta").and_then(Value::as_str) {
                    events(ModelStreamEvent::TextDelta(delta.to_owned()));
                }
            }
            Some("response.reasoning_summary_text.delta") => {
                if let Some(delta) = data.get("delta").and_then(Value::as_str) {
                    events(ModelStreamEvent::ThinkingDelta(delta.to_owned()));
                }
            }
            Some("response.output_item.added") => {
                let item = &data["item"];
                if item.get("type").and_then(Value::as_str) == Some("function_call") {
                    let index = self.next_call_index;
                    self.next_call_index += 1;
                    if let Some(item_id) = item.get("id").and_then(Value::as_str) {
                        self.item_call_indices.insert(item_id.to_owned(), index);
                    }
                    events(ModelStreamEvent::ToolCallDelta {
                        index,
                        call_id: item.get("call_id").and_then(Value::as_str).map(str::to_owned),
                        tool_name: item.get("name").and_then(Value::as_str).map(str::to_owned),
                        arguments_delta: String::new(),
                    });
                }
            }
            Some("response.function_call_arguments.delta") => {
                if let Some(delta) = data.get("delta").and_then(Value::as_str) {
                    let index = data
                        .get("item_id")
                        .and_then(Value::as_str)
                        .and_then(|id| self.item_call_indices.get(id).copied())
                        .or_else(|| {
                            data.get("output_index")
                                .and_then(Value::as_u64)
                                .map(|idx| idx as usize)
                        })
                        .unwrap_or(0);
                    events(ModelStreamEvent::ToolCallDelta {
                        index,
                        call_id: None,
                        tool_name: None,
                        arguments_delta: delta.to_owned(),
                    });
                }
            }
            Some("response.output_item.done") => {
                let item = &data["item"];
                match item.get("type").and_then(Value::as_str) {
                    Some("message") => {
                        if let Some(content) = item.get("content").and_then(Value::as_array) {
                            for part in content {
                                if part.get("type").and_then(Value::as_str) == Some("output_text")
                                    && let Some(text) = part.get("text").and_then(Value::as_str)
                                {
                                    self.text_parts.push(text.to_owned());
                                }
                            }
                        }
                    }
                    Some("function_call") => {
                        if let Some(call) = function_call(item) {
                            self.tool_calls.push(call);
                        }
                    }
                    Some("reasoning") => {
                        let summary = item
                            .get("summary")
                            .and_then(Value::as_array)
                            .map(|entries| {
                                entries
                                    .iter()
                                    .filter_map(|entry| entry.get("text").and_then(Value::as_str))
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            })
                            .filter(|text| !text.is_empty());
                        let encrypted = item
                            .get("encrypted_content")
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        let id = item.get("id").and_then(Value::as_str).map(str::to_owned);
                        if summary.is_some() || encrypted.is_some() {
                            self.reasoning.push(ReasoningBlock {
                                format: self.format_name.to_owned(),
                                kind: "reasoning".to_owned(),
                                text: summary,
                                signature: None,
                                data: encrypted,
                                id,
                                source_model: None,
                                tool_call_ids: Vec::new(),
                            });
                        }
                    }
                    _ => {}
                }
            }
            Some("response.completed") => {
                self.usage = data.pointer("/response/usage").map(parse_usage);
                if let Some(usage) = self.usage {
                    events(ModelStreamEvent::Usage(usage));
                }
                self.finish_reason = Some(if self.tool_calls.is_empty() {
                    FinishReason::Stop
                } else {
                    FinishReason::ToolCalls
                });
                return Ok(true);
            }
            Some("response.incomplete") => {
                self.usage = data.pointer("/response/usage").map(parse_usage);
                if let Some(usage) = self.usage {
                    events(ModelStreamEvent::Usage(usage));
                }
                self.finish_reason = Some(
                    match data
                        .pointer("/response/incomplete_details/reason")
                        .and_then(Value::as_str)
                    {
                        Some("max_output_tokens") => FinishReason::Length,
                        Some("content_filter") => FinishReason::ContentFilter,
                        Some(other) => FinishReason::Other(other.to_owned()),
                        None => FinishReason::Length,
                    },
                );
                return Ok(true);
            }
            Some("response.failed") => {
                let detail = data
                    .pointer("/response/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("response failed");
                return Err(ProviderError::outage(&self.provider, detail));
            }
            _ => {}
        }
        Ok(false)
    }

    fn finish(self: Box<Self>) -> Result<ModelResponse, ProviderError> {
        let text = if self.text_parts.is_empty() {
            None
        } else {
            Some(self.text_parts.concat())
        };
        Ok(ModelResponse {
            text,
            tool_calls: self.tool_calls,
            usage: self.usage,
            finish_reason: self.finish_reason,
            reasoning: self.reasoning,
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
        ModelMessage::AssistantReasoning { blocks } => blocks
            .iter()
            .filter(|block| block.format == "responses" && block.kind == "reasoning")
            .filter_map(|block| {
                let encrypted = block.data.as_deref()?;
                let mut item = json!({
                    "type": "reasoning",
                    "encrypted_content": encrypted,
                    "summary": block
                        .text
                        .as_deref()
                        .map(|text| vec![json!({ "type": "summary_text", "text": text })])
                        .unwrap_or_default(),
                });
                if let Some(id) = &block.id {
                    item["id"] = json!(id);
                }
                Some(item)
            })
            .collect(),
        ModelMessage::AssistantToolCall { call } => vec![json!({
            "type": "function_call",
            "call_id": call.call_id,
            "name": call.tool_name,
            "arguments": call.replay_arguments(),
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
