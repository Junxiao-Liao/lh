mod reasoning;
mod stream;

use rust_i18n::t;
use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::provider::{
    ModelCapabilities, ModelMessage, ModelRequest, ModelResponse, ProviderError, ReasoningBlock,
    ResponseFormat, ThinkingStyle, Usage,
    formats::format::{StreamDecoder, WireFormat, join_base, selected_level},
    http::HttpRequest,
};

use self::{
    reasoning::{LEGACY_REASONING_KIND, REASONING_ITEM_KIND, replay_reasoning_item},
    stream::ResponsesStreamDecoder,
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
                        t!(crate::provider::strings::RESPONSES_NO_BUDGET).as_ref(),
                    ));
                }
                _ => {
                    body["reasoning"] = json!({
                        "effort": level,
                        "summary": "auto",
                    });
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
            t!(
                crate::provider::strings::FORMAT_IS_STREAMED,
                format = self.name()
            )
            .as_ref(),
        ))
    }

    fn new_stream_decoder(&self, provider: &str) -> Box<dyn StreamDecoder> {
        Box::new(ResponsesStreamDecoder {
            provider: provider.to_owned(),
            format_name: self.name(),
            text_parts: Vec::new(),
            streamed_text: String::new(),
            tool_calls: Vec::new(),
            partial_calls: Vec::new(),
            reasoning: Vec::new(),
            reasoning_slots: BTreeMap::new(),
            reasoning_item_slots: HashMap::new(),
            usage: None,
            finish_reason: None,
            next_call_index: 0,
            item_call_indices: HashMap::new(),
            output_call_indices: HashMap::new(),
        })
    }
}

#[derive(Default)]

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
            .filter(|block| block.format == "responses")
            .filter_map(replay_reasoning_item)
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
                json!({ "type": "input_text", "text": t!(crate::provider::strings::IMAGE_FROM_TOOL_RESULT, call_id = call_id.as_str()).to_string() }),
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


pub(super) fn function_call(item: &Value) -> Option<ToolCall> {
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

pub(super) fn parse_usage(usage: &Value) -> Usage {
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
