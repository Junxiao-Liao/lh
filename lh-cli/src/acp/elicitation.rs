use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use lh_core::{QuestionAnswer, QuestionAsker, QuestionError, QuestionPrompt};
use tokio::sync::{mpsc, oneshot};

pub type QuestionReplySender =
    Arc<Mutex<Option<oneshot::Sender<Result<QuestionAnswer, QuestionError>>>>>;

#[derive(Clone, Debug)]
pub struct OwnedQuestionRequest {
    pub prompt: QuestionPrompt,
    pub responder: QuestionReplySender,
}

pub struct AcpAsker {
    supported: bool,
    tx: mpsc::UnboundedSender<OwnedQuestionRequest>,
    closed: Arc<AtomicBool>,
}

impl AcpAsker {
    pub fn new(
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
                "client does not advertise elicitation capability",
            ));
        }
        if self.closed.load(Ordering::Relaxed) {
            return Err(QuestionError::new("acp connection closed"));
        }
        let (answer_tx, answer_rx) = oneshot::channel();
        let request = OwnedQuestionRequest {
            prompt: prompt.clone(),
            responder: Arc::new(Mutex::new(Some(answer_tx))),
        };
        self.tx
            .send(request)
            .map_err(|_| QuestionError::new("acp elicitation handler closed"))?;
        answer_rx
            .await
            .map_err(|_| QuestionError::new("acp elicitation request dropped"))?
    }
}
