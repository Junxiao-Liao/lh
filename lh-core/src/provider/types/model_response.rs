use serde::{Deserialize, Serialize};

use super::{reasoning_block::ReasoningBlock, tool_call::ToolCall, usage::Usage};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FinishReason {
    Stop,
    Length,
    ToolCalls,
    ContentFilter,
    Other(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelResponse {
    pub text: Option<String>,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Option<Usage>,
    pub finish_reason: Option<FinishReason>,
    pub reasoning: Vec<ReasoningBlock>,
    pub protocol: Option<String>,
    pub thinking_level: Option<String>,
}
