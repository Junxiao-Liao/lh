use lh_core::{
    Action, Answer, AnswerError, Answerer, ApprovalPrompt, ExecutionLocation, GrantScope,
};
use rust_i18n::t;
use tokio::sync::{mpsc, oneshot};

use super::strings::{CANCELLED, SURFACE_UNAVAILABLE};

use crate::app::state::EngineMessage;

#[derive(Clone, Debug)]
pub struct ApprovalRequest {
    pub action: Action,
    pub reason: String,
    pub location: ExecutionLocation,
    pub scopes: Vec<GrantScope>,
}

impl ApprovalRequest {
    fn from_prompt(prompt: &ApprovalPrompt<'_>) -> Self {
        Self {
            action: prompt.action.clone(),
            reason: prompt.verdict.reason().to_owned(),
            location: prompt.location,
            scopes: prompt.scopes.to_vec(),
        }
    }
}

pub type ApprovalChannel = mpsc::UnboundedSender<EngineMessage>;

#[derive(Clone)]
pub struct InteractiveAnswerer {
    requests: ApprovalChannel,
}

impl InteractiveAnswerer {
    pub fn new(requests: ApprovalChannel) -> Self {
        Self { requests }
    }
}

#[async_trait::async_trait]
impl Answerer for InteractiveAnswerer {
    async fn decide(&self, prompt: &ApprovalPrompt<'_>) -> Result<Answer, AnswerError> {
        let request = ApprovalRequest::from_prompt(prompt);
        let (answer_tx, answer_rx) = oneshot::channel();
        self.requests
            .send(EngineMessage::Approval {
                request,
                answer: answer_tx,
            })
            .map_err(|_| AnswerError::new(t!(SURFACE_UNAVAILABLE).as_ref()))?;
        answer_rx
            .await
            .map_err(|_| AnswerError::new(t!(CANCELLED).as_ref()))
    }
}
