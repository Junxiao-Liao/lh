use super::{ModelRequest, ModelResponse, ProviderError};

pub trait Provider: Send {
    fn complete(&mut self, request: &ModelRequest) -> Result<ModelResponse, ProviderError>;
}
