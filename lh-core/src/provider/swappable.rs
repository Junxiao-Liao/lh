use std::sync::{Arc, RwLock};

use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use super::{ModelRequest, ModelResponse, ModelStreamEvent, Provider, ProviderError};

pub struct SwappableProvider {
    current: RwLock<Arc<dyn Provider>>,
}

impl SwappableProvider {
    pub fn new(provider: Arc<dyn Provider>) -> Self {
        Self {
            current: RwLock::new(provider),
        }
    }

    pub fn current(&self) -> Arc<dyn Provider> {
        Arc::clone(
            &self
                .current
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }

    pub fn replace(&self, provider: Arc<dyn Provider>) {
        *self
            .current
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = provider;
    }
}

#[async_trait::async_trait]
impl Provider for SwappableProvider {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.current().complete(request).await
    }

    async fn complete_cancellable(
        &self,
        request: &ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        self.current().complete_cancellable(request, cancel).await
    }

    async fn complete_stream(
        &self,
        request: &ModelRequest,
        events: UnboundedSender<ModelStreamEvent>,
        cancel: CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        self.current()
            .complete_stream(request, events, cancel)
            .await
    }
}
