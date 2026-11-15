use super::{tool_call::ToolCall, usage::Usage};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelResponse {
    pub text: Option<String>,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Option<Usage>,
}
