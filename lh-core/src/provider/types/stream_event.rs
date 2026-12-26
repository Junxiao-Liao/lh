use super::{request_pause::RequestPause, usage::Usage};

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
    RequestPaused(RequestPause),
    Notice(String),
}

impl ModelStreamEvent {
    pub(crate) fn is_answer_part(&self) -> bool {
        matches!(
            self,
            Self::TextDelta(_) | Self::ThinkingDelta(_) | Self::ToolCallDelta { .. }
        )
    }
}
