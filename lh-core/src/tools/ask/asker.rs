use rust_i18n::t;
use std::{error::Error, fmt};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionOption {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionItem {
    pub question: String,
    pub header: Option<String>,
    pub options: Vec<QuestionOption>,
    pub allow_freeform: bool,
    pub allow_multiple: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestionPrompt {
    pub call_id: String,
    pub questions: Vec<QuestionItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuestionAnswer {
    Answered(String),
    Declined,
    Cancelled,
}

#[derive(Debug)]
pub struct QuestionError {
    message: String,
    unavailable: bool,
}

impl QuestionError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            unavailable: false,
        }
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            unavailable: true,
        }
    }

    pub fn is_unavailable(&self) -> bool {
        self.unavailable
    }
}

impl fmt::Display for QuestionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.message)
    }
}

impl Error for QuestionError {}

#[async_trait::async_trait]
pub trait QuestionAsker: Send + Sync {
    fn supports_questions(&self) -> bool {
        true
    }

    async fn ask(&self, prompt: &QuestionPrompt) -> Result<QuestionAnswer, QuestionError>;
}

pub struct UnavailableAsker;

#[async_trait::async_trait]
impl QuestionAsker for UnavailableAsker {
    fn supports_questions(&self) -> bool {
        false
    }

    async fn ask(&self, _prompt: &QuestionPrompt) -> Result<QuestionAnswer, QuestionError> {
        Err(QuestionError::unavailable(
            t!(crate::tools::strings::ASK_NO_QUESTION_SURFACE).as_ref(),
        ))
    }
}
