use tokio::sync::{mpsc, oneshot};

use crate::{app::state::EngineMessage, approval::ActionDetails};

pub struct InteractiveTrustDecider {
    pub engine_tx: mpsc::UnboundedSender<EngineMessage>,
}

#[async_trait::async_trait]
impl lh_core::api::extensions::TrustDecider for InteractiveTrustDecider {
    async fn decide(&self, name: &str, summary: &str) -> bool {
        let details = ActionDetails::Text(summary.to_owned());
        ask_for_trust(&self.engine_tx, name, details).await
    }

    async fn decide_workflow(&self, name: &str, script: &str, arguments: &str) -> bool {
        let details = ActionDetails::workflow(script, arguments);
        ask_for_trust(&self.engine_tx, name, details).await
    }
}

async fn ask_for_trust(
    engine_tx: &mpsc::UnboundedSender<EngineMessage>,
    name: &str,
    details: ActionDetails,
) -> bool {
    let (answer, response) = oneshot::channel();
    let prompt = EngineMessage::TrustPrompt {
        name: name.to_owned(),
        details,
        answer,
    };
    engine_tx.send(prompt).is_ok() && response.await.unwrap_or(false)
}
