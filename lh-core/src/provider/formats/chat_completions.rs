use rust_i18n::t;
use serde_json::{Map, Value, json};

use super::{
    chat_reasoning::{self, ChatReasoning},
    format::{StreamDecoder, WireFormat, join_base, selected_level},
};
use crate::provider::{
    FinishReason, ModelCapabilities, ModelRequest, ModelResponse, ModelStreamEvent, ProviderError,
    ResponseFormat, ThinkingStyle, ToolCall, ToolUse, Usage,
    http::{HttpRequest, SseEvent},
};

pub(crate) struct ChatCompletions;

impl WireFormat for ChatCompletions {
    fn name(&self) -> &'static str {
        chat_reasoning::NAME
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
            Value::Object(body).to_string(),
        ))
    }

    fn build_stream_request(
        &self,
        base_url: &str,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<HttpRequest, ProviderError> {
        let mut body = self.body(request, capabilities)?;
        body.insert("stream".to_owned(), json!(true));
        body.insert(
            "stream_options".to_owned(),
            json!({ "include_usage": true }),
        );
        Ok(HttpRequest::post(
            self.endpoint(base_url),
            "application/json",
            Value::Object(body).to_string(),
        ))
    }

    fn uses_stream(&self) -> bool {
        false
    }

    fn parse_response(&self, provider: &str, body: &str) -> Result<ModelResponse, ProviderError> {
        let value: Value = serde_json::from_str(body)
            .map_err(|error| ProviderError::invalid_request(provider, error.to_string()))?;
        let choice = value.pointer("/choices/0").ok_or_else(|| {
            ProviderError::invalid_request(
                provider,
                t!(crate::provider::strings::RESPONSE_NO_CHOICE).as_ref(),
            )
        })?;
        let message = choice.get("message").ok_or_else(|| {
            ProviderError::invalid_request(
                provider,
                t!(crate::provider::strings::RESPONSE_NO_CHOICE).as_ref(),
            )
        })?;
        let text = message
            .get("content")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned);
        let mut reasoning = ChatReasoning::default();
        reasoning.collect(message, false, &|_| {});
        let tool_calls: Vec<_> = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .map_or_default(|calls| calls.iter().filter_map(tool_call_json).collect());
        let reasoning = reasoning.finish(&tool_calls);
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
            protocol: None,
            thinking_level: None,
        })
    }

    fn new_stream_decoder(&self, provider: &str) -> Box<dyn StreamDecoder> {
        Box::new(ChatCompletionsStreamDecoder {
            provider: provider.to_owned(),
            text: String::new(),
            reasoning: ChatReasoning::default(),
            calls: Vec::new(),
            usage: None,
            finish_reason: None,
        })
    }
}

struct ChatCompletionsStreamDecoder {
    provider: String,
    text: String,
    reasoning: ChatReasoning,
    calls: Vec<PartialCall>,
    usage: Option<Usage>,
    finish_reason: Option<FinishReason>,
}

impl StreamDecoder for ChatCompletionsStreamDecoder {
    fn on_event(
        &mut self,
        event: &SseEvent,
        events: &dyn Fn(ModelStreamEvent),
    ) -> Result<bool, ProviderError> {
        if event.data == "[DONE]" {
            return Ok(true);
        }
        let data: Value = serde_json::from_str(&event.data)
            .map_err(|error| ProviderError::invalid_request(&self.provider, error.to_string()))?;
        if let Some(value) = data.get("usage").filter(|value| !value.is_null()) {
            let parsed = parse_usage(value);
            events(ModelStreamEvent::Usage(parsed));
            self.usage = Some(parsed);
        }
        if let Some(reason) = data
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
        {
            self.finish_reason = Some(parse_finish_reason(reason));
        }
        let Some(delta) = data.pointer("/choices/0/delta") else {
            return Ok(false);
        };
        self.reasoning.collect(delta, true, events);
        if let Some(content) = delta.get("content").and_then(Value::as_str) {
            self.text.push_str(content);
            events(ModelStreamEvent::TextDelta(content.to_owned()));
        }
        if let Some(fragments) = delta.get("tool_calls").and_then(Value::as_array) {
            for fragment in fragments {
                let index = fragment.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if self.calls.len() <= index {
                    self.calls.resize_with(index + 1, PartialCall::default);
                }
                let Some(call) = self.calls.get_mut(index) else {
                    continue;
                };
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
        Ok(false)
    }

    fn finish(self: Box<Self>) -> Result<ModelResponse, ProviderError> {
        let tool_calls: Vec<_> = self
            .calls
            .into_iter()
            .filter(|call| !call.id.is_empty())
            .map(|call| ToolCall {
                call_id: call.id,
                tool_name: call.name,
                arguments: call.arguments,
            })
            .collect();
        let reasoning = self.reasoning.finish(&tool_calls);
        Ok(ModelResponse {
            text: if self.text.is_empty() {
                None
            } else {
                Some(self.text)
            },
            tool_calls,
            usage: self.usage,
            finish_reason: self.finish_reason,
            reasoning,
            protocol: None,
            thinking_level: None,
        })
    }
}

impl ChatCompletions {
    fn body(
        &self,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<Map<String, Value>, ProviderError> {
        let mut messages: Vec<Value> = request
            .system
            .iter()
            .map(|section| json!({ "role": "system", "content": section }))
            .collect();
        messages.extend(super::chat_messages::build(&request.messages, capabilities));
        let mut body = Map::new();
        body.insert("model".to_owned(), json!(request.model));
        body.insert("messages".to_owned(), Value::Array(messages));
        if let Some(max_output_tokens) = request.max_output_tokens {
            body.insert("max_tokens".to_owned(), json!(max_output_tokens));
        }
        if let Some(response_format) = &request.response_format {
            let value = match response_format {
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
            body.insert("response_format".to_owned(), value);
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
            body.insert("tools".to_owned(), Value::Array(tools));
            let tool_choice = match request.tool_use {
                ToolUse::Allowed => "auto",
                ToolUse::Forbidden => "none",
            };
            body.insert("tool_choice".to_owned(), json!(tool_choice));
        }
        if let Some(level) = selected_level(self.name(), request, capabilities)? {
            match capabilities.thinking_style {
                Some(ThinkingStyle::Budget) => {
                    return Err(ProviderError::invalid_request(
                        self.name(),
                        t!(crate::provider::strings::CHAT_COMPLETIONS_NO_BUDGET).as_ref(),
                    ));
                }
                _ => {
                    body.insert("reasoning_effort".to_owned(), json!(level));
                }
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
