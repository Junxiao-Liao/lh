use super::tool_call::ToolCall;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelResponse {
    pub text: Option<String>,
    pub tool_calls: Vec<ToolCall>,
}
