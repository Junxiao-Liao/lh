use rust_i18n::t;
use std::{error::Error, fmt};
use tokio_util::sync::CancellationToken;

use crate::tools::approval::{
    action::{Action, ExecutionLocation},
    grant_key::GrantKey,
    verdict::{GrantScope, StoredGrantScope, Verdict},
};

#[derive(Debug)]
pub struct AnswerError {
    message: String,
}

impl AnswerError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for AnswerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.message)
    }
}

impl Error for AnswerError {}

pub struct ApprovalPrompt<'a> {
    pub action: &'a Action,
    pub verdict: &'a Verdict,
    pub location: ExecutionLocation,
    pub scopes: &'a [GrantScope],
    pub grant_key: Option<&'a GrantKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Once,
    Forever(StoredGrantScope),
    Reject,
}

#[async_trait::async_trait]
pub trait Answerer: Send + Sync {
    async fn decide(
        &self,
        prompt: &ApprovalPrompt<'_>,
        cancel: &CancellationToken,
    ) -> Result<Answer, AnswerError>;
}

pub struct UnavailableAnswerer;

#[async_trait::async_trait]
impl Answerer for UnavailableAnswerer {
    async fn decide(
        &self,
        _prompt: &ApprovalPrompt<'_>,
        _cancel: &CancellationToken,
    ) -> Result<Answer, AnswerError> {
        Err(AnswerError::new(
            t!(crate::tools::approval::strings::NO_USER_ANSWER).as_ref(),
        ))
    }
}
