use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

use crate::provider::{
    ModelEntry, ModelRequest, ModelResponse, ModelStreamEvent, ProviderError, RequestPause,
};

#[async_trait::async_trait]
pub trait Provider: Send + Sync {
    async fn find_model(&self, model_id: &str) -> Option<ModelEntry>;

    async fn complete_stream(
        &self,
        request: &ModelRequest,
        events: UnboundedSender<ModelStreamEvent>,
        cancel: CancellationToken,
    ) -> Result<ModelResponse, ProviderError>;
}

pub(crate) async fn complete_answer(
    provider: &dyn Provider,
    request: &ModelRequest,
    on_pause: &(dyn Fn(RequestPause) + Send + Sync),
    cancel: CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let (events, mut received) = unbounded_channel();
    let report_pauses = async {
        while let Some(event) = received.recv().await {
            if let ModelStreamEvent::RequestPaused(pause) = event {
                on_pause(pause);
            }
        }
    };
    tokio::join!(
        provider.complete_stream(request, events, cancel),
        report_pauses
    )
    .0
}
