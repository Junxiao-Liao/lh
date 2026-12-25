use super::usage::Usage;

#[derive(Clone, Debug, PartialEq)]
pub enum ModelStreamEvent {
    TextDelta(String),
    ThinkingDelta(String),
    ToolCallDelta {
        index: usize,
        call_id: Option<String>,
        tool_name: Option<String>,
        arguments_delta: String,
    },
    Usage(Usage),
    AnswerRestarted,
}

impl ModelStreamEvent {
    pub(crate) fn is_answer_part(&self) -> bool {
        matches!(
            self,
            Self::TextDelta(_) | Self::ThinkingDelta(_) | Self::ToolCallDelta { .. }
        )
    }
}
