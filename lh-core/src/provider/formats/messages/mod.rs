mod cache_marks;
mod conversation;
mod output_limit;
mod stream;

pub(crate) use output_limit::lower_output_limit;

use rust_i18n::t;
use serde_json::{Map, Value, json};

use super::format::{StreamDecoder, WireFormat, join_base, selected_level};
use crate::provider::{
    ModelCapabilities, ModelMessage, ModelRequest, ModelResponse, ProviderError, ResponseFormat,
    ThinkingStyle, ToolUse, UNKNOWN_OUTPUT_LIMIT, http::HttpRequest,
};

use self::{
    cache_marks::{mark_last, mark_turn_ends},
    conversation::conversation_json,
    stream::MessagesStreamDecoder,
};

const ANTHROPIC_VERSION: &str = "2023-06-01";

pub(crate) struct Messages;

fn has_lost_its_thinking(messages: &[ModelMessage]) -> bool {
    let mut has_open_call = false;
    for message in messages.iter().rev() {
        match message {
            ModelMessage::AssistantReasoning { .. } => return false,
            ModelMessage::AssistantToolCall { .. } => has_open_call = true,
            ModelMessage::Assistant { .. } if !has_open_call => return false,
            ModelMessage::User { .. } if has_open_call => return true,
            _ => {}
        }
    }
    has_open_call
}

fn output_tokens(request: &ModelRequest, capabilities: &ModelCapabilities) -> u64 {
    request
        .max_output_tokens
        .or(capabilities.output_limit)
        .unwrap_or(UNKNOWN_OUTPUT_LIMIT)
}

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
        let mut messages = conversation_json(&request.messages, capabilities);
        mark_turn_ends(&mut messages);
        let level = selected_level(self.name(), request, capabilities)?;
        let mut max_tokens = output_tokens(request, capabilities);
        let mut body = Map::new();
        body.insert("model".to_owned(), json!(request.model));
        body.insert("messages".to_owned(), Value::Array(messages));
        if !request.system.is_empty() {
            let mut system: Vec<Value> = request
                .system
                .iter()
                .filter(|text| !text.trim().is_empty())
                .map(|text| json!({ "type": "text", "text": text }))
                .collect();
            mark_last(&mut system);
            body.insert("system".to_owned(), Value::Array(system));
        }
        let mut output_config = Map::new();
        if let Some(level) = &level {
            match capabilities.thinking_style {
                Some(ThinkingStyle::Budget) if has_lost_its_thinking(&request.messages) => {}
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
            let mut tools: Vec<Value> = request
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
            mark_last(&mut tools);
            body.insert("tools".to_owned(), Value::Array(tools));
            let tool_choice = match request.tool_use {
                ToolUse::Allowed => "auto",
                ToolUse::Forbidden => "none",
            };
            body.insert("tool_choice".to_owned(), json!({ "type": tool_choice }));
        }
        Ok(HttpRequest::post(
            self.endpoint(base_url),
            "application/json",
            Value::Object(body).to_string(),
        )
        .with_header("anthropic-version", ANTHROPIC_VERSION))
    }

    fn output_tokens_asked_for(
        &self,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Option<u64> {
        Some(output_tokens(request, capabilities))
    }

    fn parse_response(
        &self,
        provider: &str,
        _answer: &Value,
    ) -> Result<ModelResponse, ProviderError> {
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
        Box::new(MessagesStreamDecoder::new(provider, self.name()))
    }
}
