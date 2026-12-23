use lh_core::api::tools::{QuestionAnswer, QuestionAsker, QuestionError, QuestionPrompt};
use rust_i18n::t;
use tokio::sync::{mpsc, oneshot};

use super::strings::SURFACE_UNAVAILABLE;

use crate::app::state::EngineMessage;

pub type QuestionChannel = mpsc::UnboundedSender<EngineMessage>;

#[derive(Clone)]
pub struct InteractiveAsker {
    requests: QuestionChannel,
}

impl InteractiveAsker {
    pub fn new(requests: QuestionChannel) -> Self {
        Self { requests }
    }
}

#[async_trait::async_trait]
impl QuestionAsker for InteractiveAsker {
    async fn ask(&self, prompt: &QuestionPrompt) -> Result<QuestionAnswer, QuestionError> {
        let (answer_tx, answer_rx) = oneshot::channel();
        self.requests
            .send(EngineMessage::Question {
                prompt: prompt.clone(),
                answer: answer_tx,
            })
            .map_err(|_| QuestionError::unavailable(t!(SURFACE_UNAVAILABLE).as_ref()))?;
        Ok(answer_rx.await.unwrap_or(QuestionAnswer::Cancelled))
    }
}
