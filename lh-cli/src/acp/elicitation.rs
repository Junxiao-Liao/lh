use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use lh_core::api::tools::{QuestionAnswer, QuestionAsker, QuestionError, QuestionPrompt};
use tokio::sync::{mpsc, oneshot};

pub(super) type QuestionReplySender =
    Arc<Mutex<Option<oneshot::Sender<Result<QuestionAnswer, QuestionError>>>>>;

#[derive(Clone, Debug)]
pub(super) struct OwnedQuestionRequest {
    pub prompt: QuestionPrompt,
    pub responder: QuestionReplySender,
}

pub(super) struct AcpAsker {
    supported: bool,
    tx: mpsc::UnboundedSender<OwnedQuestionRequest>,
    closed: Arc<AtomicBool>,
}

impl AcpAsker {
    pub(super) fn new(
        supported: bool,
        tx: mpsc::UnboundedSender<OwnedQuestionRequest>,
        closed: Arc<AtomicBool>,
    ) -> Self {
        Self {
            supported,
            tx,
            closed,
        }
    }
}

#[async_trait::async_trait]
impl QuestionAsker for AcpAsker {
    fn supports_questions(&self) -> bool {
        self.supported
    }

    async fn ask(&self, prompt: &QuestionPrompt) -> Result<QuestionAnswer, QuestionError> {
        if !self.supported {
            return Err(QuestionError::unavailable(
                rust_i18n::t!(super::strings::ERROR_NO_ELICITATION).as_ref(),
            ));
        }
        if self.closed.load(Ordering::Relaxed) {
            return Err(QuestionError::new(
                rust_i18n::t!(super::strings::ERROR_CONNECTION_CLOSED).as_ref(),
            ));
        }
        let (answer_tx, answer_rx) = oneshot::channel();
        let request = OwnedQuestionRequest {
            prompt: prompt.clone(),
            responder: Arc::new(Mutex::new(Some(answer_tx))),
        };
        self.tx.send(request).map_err(|_| {
            QuestionError::new(
                rust_i18n::t!(super::strings::ERROR_ELICITATION_HANDLER_CLOSED).as_ref(),
            )
        })?;
        answer_rx.await.map_err(|_| {
            QuestionError::new(rust_i18n::t!(super::strings::ERROR_ELICITATION_DROPPED).as_ref())
        })?
    }
}
