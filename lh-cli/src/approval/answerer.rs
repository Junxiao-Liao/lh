use lh_core::api::tools::{
    Action, Answer, AnswerError, Answerer, ApprovalPrompt, GrantKey, GrantScope,
};
use rust_i18n::t;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::strings::{CANCELLED, SURFACE_UNAVAILABLE};

use crate::app::state::EngineMessage;

#[derive(Clone, Debug)]
pub struct ApprovalRequest {
    pub action: Action,
    pub reason: String,
    pub scopes: Vec<GrantScope>,
    pub always: Option<GrantKey>,
}

impl ApprovalRequest {
    fn from_prompt(prompt: &ApprovalPrompt<'_>) -> Self {
        Self {
            action: prompt.action.clone(),
            reason: prompt.verdict.reason().to_owned(),
            scopes: prompt.scopes.to_vec(),
            always: always_key(prompt).cloned(),
        }
    }
}

pub fn always_key<'a>(prompt: &ApprovalPrompt<'a>) -> Option<&'a GrantKey> {
    prompt
        .grant_key
        .filter(|_| prompt.scopes.iter().any(|scope| *scope != GrantScope::Once))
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
    async fn decide(
        &self,
        prompt: &ApprovalPrompt<'_>,
        cancel: &CancellationToken,
    ) -> Result<Answer, AnswerError> {
        if cancel.is_cancelled() {
            return Err(AnswerError::new(t!(CANCELLED).as_ref()));
        }
        let request = ApprovalRequest::from_prompt(prompt);
        let (answer_tx, answer_rx) = oneshot::channel();
        self.requests
            .send(EngineMessage::Approval {
                request,
                answer: answer_tx,
            })
            .map_err(|_| AnswerError::new(t!(SURFACE_UNAVAILABLE).as_ref()))?;
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(AnswerError::new(t!(CANCELLED).as_ref())),
            result = answer_rx => result.map_err(|_| AnswerError::new(t!(CANCELLED).as_ref())),
        }
    }
}
