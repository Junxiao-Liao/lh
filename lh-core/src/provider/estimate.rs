use super::{ModelMessage, ModelRequest, ReasoningBlock, ToolDefinition};

pub(crate) const CHARACTERS_PER_TOKEN: u64 = 3;
pub(crate) const TOKENS_OF_AN_IMAGE: u64 = 1200;
pub(crate) const TOKENS_AROUND_A_MESSAGE: u64 = 4;

pub(crate) fn estimate_text_tokens(text: &str) -> u64 {
    let chars = text.chars().count() as u64;
    chars.div_ceil(CHARACTERS_PER_TOKEN)
}

pub(crate) fn estimate_reasoning_tokens(blocks: &[ReasoningBlock]) -> u64 {
    blocks
        .iter()
        .flat_map(|block| [&block.text, &block.data])
        .flatten()
        .map(|text| estimate_text_tokens(text))
        .sum()
}

pub(crate) fn estimate_message_tokens(message: &ModelMessage) -> u64 {
    let content = match message {
        ModelMessage::User { text } | ModelMessage::Assistant { text } => {
            estimate_text_tokens(text)
        }
        ModelMessage::AssistantReasoning { blocks } => estimate_reasoning_tokens(blocks),
        ModelMessage::AssistantToolCall { call } => {
            estimate_text_tokens(&call.tool_name) + estimate_text_tokens(&call.arguments)
        }
        ModelMessage::ToolResult { text, images, .. } => {
            estimate_text_tokens(text) + images.len() as u64 * TOKENS_OF_AN_IMAGE
        }
    };
    content + TOKENS_AROUND_A_MESSAGE
}

pub(crate) fn estimate_tool_tokens(tool: &ToolDefinition) -> u64 {
    estimate_text_tokens(&tool.name)
        + estimate_text_tokens(&tool.description)
        + estimate_text_tokens(&tool.input_schema.to_string())
}

pub(crate) fn estimate_request_tokens(request: &ModelRequest) -> u64 {
    request
        .system
        .iter()
        .map(|section| estimate_text_tokens(section))
        .sum::<u64>()
        + request
            .messages
            .iter()
            .map(estimate_message_tokens)
            .sum::<u64>()
        + request.tools.iter().map(estimate_tool_tokens).sum::<u64>()
}
