use super::{ModelRequest, ModelResponse, ProviderError};

#[async_trait::async_trait]
pub trait Provider: Send + Sync {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError>;
}
