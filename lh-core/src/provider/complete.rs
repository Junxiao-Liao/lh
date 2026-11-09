use crate::store::{ModelRequest, ModelResponse, ProviderError};

#[async_trait::async_trait]
pub trait Provider: Send {
    async fn complete(&mut self, request: &ModelRequest) -> Result<ModelResponse, ProviderError>;
}
