use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio_util::sync::CancellationToken;

use super::{ModelEntry, ModelRequest, ModelResponse, ModelStreamEvent, ProviderError};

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
    cancel: CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    let (events, _) = unbounded_channel();
    provider.complete_stream(request, events, cancel).await
}
