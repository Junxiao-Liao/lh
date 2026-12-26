use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use crate::provider::{
    ModelResponse, ModelStreamEvent, ProviderError,
    formats::StreamDecoder,
    http::{HttpError, SseStream},
    strings::ANSWER_CUT_OFF,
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
            HttpError::Transport(detail) | HttpError::InvalidRequest(detail) => {
                ProviderError::network(provider, detail)
            }
        })?;
        if decoder.on_event(&event, events)? {
            return decoder.finish();
        }
    }
    let response = decoder.finish()?;
    if response.finish_reason.is_none() {
        let cut_off = t!(ANSWER_CUT_OFF).to_string();
        return Err(ProviderError::network(provider, cut_off));
    }
    Ok(response)
}
