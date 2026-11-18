use std::sync::{Arc, atomic::AtomicBool};

use tokio::sync::mpsc::UnboundedSender;

use super::{ModelRequest, ModelResponse, ModelStreamEvent, ProviderError};

#[async_trait::async_trait]
pub trait Provider: Send + Sync {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError>;

    /// Streams one request's increments into `events` and returns the final
    /// response. `cancel` is checked between wire events; a cancelled call
    /// fails with `ProviderErrorKind::Cancelled` after the usage received so
    /// far was emitted. The default serves providers without a streaming
    /// route: one whole-answer increment after the one-shot call.
    async fn complete_stream(
        &self,
        request: &ModelRequest,
        events: UnboundedSender<ModelStreamEvent>,
        cancel: Arc<AtomicBool>,
    ) -> Result<ModelResponse, ProviderError> {
        let _ = cancel;
        let response = self.complete(request).await?;
        if let Some(text) = &response.text {
            let _ = events.send(ModelStreamEvent::TextDelta(text.clone()));
        }
        if let Some(usage) = response.usage {
            let _ = events.send(ModelStreamEvent::Usage(usage));
        }
        Ok(response)
    }
}