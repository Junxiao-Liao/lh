use std::sync::{Arc, RwLock};

use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use super::{ModelEntry, ModelRequest, ModelResponse, ModelStreamEvent, Provider, ProviderError};

pub(crate) struct SwappableProvider {
    current: RwLock<Arc<dyn Provider>>,
}

impl SwappableProvider {
    pub(crate) fn new(provider: Arc<dyn Provider>) -> Self {
        Self {
            current: RwLock::new(provider),
        }
    }

    pub(crate) fn current(&self) -> Arc<dyn Provider> {
        Arc::clone(
            &self
                .current
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }

    pub(crate) fn replace(&self, provider: Arc<dyn Provider>) {
        *self
            .current
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = provider;
    }
}

#[async_trait::async_trait]
impl Provider for SwappableProvider {
    async fn find_model(&self, model_id: &str) -> Option<ModelEntry> {
        self.current().find_model(model_id).await
    }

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
