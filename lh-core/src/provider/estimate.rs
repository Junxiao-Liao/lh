use super::{ModelMessage, ModelRequest, ToolDefinition};

const IMAGE_CHARS: u64 = 4800;

pub fn estimate_text_tokens(text: &str) -> u64 {
    let chars = text.chars().count() as u64;
    chars.div_ceil(4)
}

fn estimate_images(count: usize) -> u64 {
    (count as u64 * IMAGE_CHARS).div_ceil(4)
}

pub fn estimate_message_tokens(message: &ModelMessage) -> u64 {
    match message {
        ModelMessage::User { text } | ModelMessage::Assistant { text } => {
            estimate_text_tokens(text)
        }
        ModelMessage::AssistantReasoning { blocks } => blocks
            .iter()
            .map(|block| {
                block
                    .text
                    .as_deref()
                    .map(estimate_text_tokens)
                    .unwrap_or(0)
            })
            .sum(),
        ModelMessage::AssistantToolCall { call } => {
            estimate_text_tokens(&call.tool_name) + estimate_text_tokens(&call.arguments)
        }
        ModelMessage::ToolResult { text, images, .. } => {
            estimate_text_tokens(text) + estimate_images(images.len())
        }
    }
}

pub fn estimate_tool_tokens(tool: &ToolDefinition) -> u64 {
    estimate_text_tokens(&tool.name)
        + estimate_text_tokens(&tool.description)
        + estimate_text_tokens(&tool.input_schema.to_string())
}

pub fn estimate_request_tokens(request: &ModelRequest) -> u64 {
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
