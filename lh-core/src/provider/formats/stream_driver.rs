use tokio_util::sync::CancellationToken;

use crate::provider::{
    ModelResponse, ModelStreamEvent, ProviderError,
    formats::StreamDecoder,
    http::{HttpError, SseStream},
};

pub(crate) async fn drive_stream(
    provider: &str,
    mut decoder: Box<dyn StreamDecoder>,
    stream: &mut SseStream,
    events: &(dyn Fn(ModelStreamEvent) + Send + Sync),
    cancel: &CancellationToken,
) -> Result<ModelResponse, ProviderError> {
    while let Some(next) = stream.next_event(cancel).await {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled(provider));
        }
        let event = next.map_err(|error| match error {
            HttpError::Cancelled => ProviderError::cancelled(provider),
            HttpError::Transport(detail) => ProviderError::network(provider, detail),
        })?;
        if decoder.on_event(&event, events)? {
            break;
        }
    }
    decoder.finish()
}
