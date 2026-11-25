use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use tokio::sync::mpsc::UnboundedSender;

use super::{ModelRequest, ModelResponse, ModelStreamEvent, ProviderError};

#[async_trait::async_trait]
pub trait Provider: Send + Sync {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError>;

    async fn complete_cancellable(
        &self,
        request: &ModelRequest,
        cancel: Arc<AtomicBool>,
    ) -> Result<ModelResponse, ProviderError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProviderError::cancelled("provider"));
        }
        self.complete(request).await
    }

    async fn complete_stream(
        &self,
        request: &ModelRequest,
        events: UnboundedSender<ModelStreamEvent>,
        cancel: Arc<AtomicBool>,
    ) -> Result<ModelResponse, ProviderError> {
        let response = self.complete_cancellable(request, cancel).await?;
        for block in &response.reasoning {
            if let Some(text) = &block.text
                && !text.is_empty()
            {
                let _ = events.send(ModelStreamEvent::ThinkingDelta(text.clone()));
            }
        }
        if let Some(text) = &response.text {
            let _ = events.send(ModelStreamEvent::TextDelta(text.clone()));
        }
        for (index, call) in response.tool_calls.iter().enumerate() {
            let _ = events.send(ModelStreamEvent::ToolCallDelta {
                index,
                call_id: Some(call.call_id.clone()),
                tool_name: Some(call.tool_name.clone()),
                arguments_delta: call.arguments.clone(),
            });
        }
        if let Some(usage) = response.usage {
            let _ = events.send(ModelStreamEvent::Usage(usage));
        }
        Ok(response)
    }
}
