use super::{image_part::ImagePart, reasoning_block::ReasoningBlock, tool_call::ToolCall};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelMessage {
    User {
        text: String,
    },
    Assistant {
        text: String,
    },
    AssistantReasoning {
        blocks: Vec<ReasoningBlock>,
    },
    AssistantToolCall {
        call: ToolCall,
    },
    ToolResult {
        call_id: String,
        text: String,
        images: Vec<ImagePart>,
    },
}
