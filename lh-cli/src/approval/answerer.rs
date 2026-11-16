//! The interactive answerer: bridges the engine's `Answerer` trait to the TUI
//! modal over the app's engine channel. An unavailable UI fails closed rather
//! than hanging.

use lh_core::{Action, Answer, AnswerError, Answerer, ApprovalPrompt, ExecutionLocation, GrantScope};
use tokio::sync::{mpsc, oneshot};

use crate::app::state::EngineMessage;

/// An owned approval request sent to the UI. The engine's prompt borrows its
/// action and verdict, so the bridge copies what the modal needs.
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
            .map_err(|_| AnswerError::new("the approval surface is unavailable"))?;
        answer_rx
            .await
            .map_err(|_| AnswerError::new("the approval was cancelled"))
    }
}