use tokio::sync::{mpsc, oneshot};

use crate::app::state::EngineMessage;

pub struct InteractiveTrustDecider {
    pub engine_tx: mpsc::UnboundedSender<EngineMessage>,
}

#[async_trait::async_trait]
impl lh_core::api::extensions::TrustDecider for InteractiveTrustDecider {
    async fn decide(&self, name: &str, summary: &str) -> bool {
        let (answer, response) = oneshot::channel();
        if self
            .engine_tx
            .send(EngineMessage::TrustPrompt {
                name: name.to_owned(),
                summary: summary.to_owned(),
                answer,
            })
            .is_err()
        {
            return false;
        }
        response.await.unwrap_or(false)
    }
}
