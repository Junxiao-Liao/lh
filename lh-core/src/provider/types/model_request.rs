use serde_json::Value;

use super::{model_message::ModelMessage, tool_definition::ToolDefinition};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResponseFormat {
    JsonObject,
    JsonSchema {
        name: String,
        schema: Value,
        strict: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolUse {
    #[default]
    Allowed,
    Forbidden,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RetryPatience {
    #[default]
    Outage,
    Overflow,
    Brief,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelRequest {
    pub model: String,
    pub system: Vec<String>,
    pub messages: Vec<ModelMessage>,
    pub tools: Vec<ToolDefinition>,
    pub tool_use: ToolUse,
    pub thinking: f64,
    pub max_output_tokens: Option<u64>,
    pub response_format: Option<ResponseFormat>,
    pub patience: RetryPatience,
}
