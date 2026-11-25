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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelRequest {
    pub model: String,
    pub system: Vec<String>,
    pub messages: Vec<ModelMessage>,
    pub tools: Vec<ToolDefinition>,
    pub thinking: f64,
    pub max_output_tokens: Option<u64>,
    pub temperature: Option<f64>,
    pub response_format: Option<ResponseFormat>,
}
