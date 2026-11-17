use super::{model_message::ModelMessage, tool_definition::ToolDefinition};

/// One model request: the model id within the bound provider, the ordered
/// prefix sections (guidance, memory index, session plan), the portable
/// message history, the offered tools and the canonical thinking value. The
/// format resolves the model's capability set and translates these fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelRequest {
    pub model: String,
    pub system: Vec<String>,
    pub messages: Vec<ModelMessage>,
    pub tools: Vec<ToolDefinition>,
    pub thinking: f64,
}
