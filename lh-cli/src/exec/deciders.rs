use std::sync::{Arc, Mutex};

use lh_core::{
    Answer, AnswerError, Answerer, ApprovalPrompt, QuestionAnswer, QuestionAsker, QuestionError,
    QuestionPrompt,
};

use super::output::{PendingApproval, PendingQuestion, QuestionOptionOutput, redact_text};

#[derive(Clone)]
pub struct HeadlessAnswerer {
    pending: Arc<Mutex<Option<PendingApproval>>>,
    secrets: Arc<Vec<String>>,
}

impl HeadlessAnswerer {
    pub fn new(secrets: Arc<Vec<String>>) -> Self {
        Self {
            pending: Arc::new(Mutex::new(None)),
            secrets,
        }
    }

    pub fn take_pending(&self) -> Option<PendingApproval> {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

#[async_trait::async_trait]
impl Answerer for HeadlessAnswerer {
    async fn decide(&self, prompt: &ApprovalPrompt<'_>) -> Result<Answer, AnswerError> {
        let recorded = PendingApproval {
            action_kind: prompt.action.kind().to_owned(),
            resource: redact_text(&prompt.action.resource(), &self.secrets),
            location: match prompt.location {
                lh_core::ExecutionLocation::Host => "host",
                lh_core::ExecutionLocation::Sandbox => "sandbox",
            },
            reason: redact_text(prompt.verdict.reason(), &self.secrets),
        };
        *self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(recorded);
        Ok(Answer::Reject)
    }
}

#[derive(Clone)]
pub struct HeadlessAsker {
    pending: Arc<Mutex<Option<PendingQuestion>>>,
    secrets: Arc<Vec<String>>,
}

impl HeadlessAsker {
    pub fn new(secrets: Arc<Vec<String>>) -> Self {
        Self {
            pending: Arc::new(Mutex::new(None)),
            secrets,
        }
    }

    pub fn take_pending(&self) -> Option<PendingQuestion> {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

#[async_trait::async_trait]
impl QuestionAsker for HeadlessAsker {
    async fn ask(&self, prompt: &QuestionPrompt) -> Result<QuestionAnswer, QuestionError> {
        let recorded = PendingQuestion {
            question: redact_text(&prompt.question, &self.secrets),
            options: prompt
                .options
                .iter()
                .map(|option| QuestionOptionOutput {
                    label: redact_text(&option.label, &self.secrets),
                    description: option
                        .description
                        .as_deref()
                        .map(|text| redact_text(text, &self.secrets)),
                })
                .collect(),
            allow_freeform: prompt.allow_freeform,
            allow_multiple: prompt.allow_multiple,
        };
        *self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(recorded);
        Err(QuestionError::unavailable("needs_input"))
    }
}
