use tokio_util::sync::CancellationToken;

use crate::{
    provider::{ModelMessage, ModelRequest, Provider, Usage},
    store::TimestampMs,
};

use super::{error::CompactionError, summary::summary_instruction};

pub(crate) struct SummaryCall {
    pub text: String,
    pub usage: Option<Usage>,
    pub protocol: Option<String>,
    pub thinking_level: Option<String>,
    pub duration_ms: u64,
}

pub(crate) async fn summarize(
    provider: &dyn Provider,
    model: &str,
    thinking: f64,
    input: &str,
    instructions: Option<&str>,
    cancel: CancellationToken,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<SummaryCall, CompactionError> {
    let request = ModelRequest {
        model: model.to_owned(),
        system: vec![summary_instruction(instructions)],
        messages: vec![ModelMessage::User {
            text: input.to_owned(),
        }],
        tools: Vec::new(),
        thinking,
        ..Default::default()
    };
    let start = now();
    let response = provider.complete_cancellable(&request, cancel).await?;
    let duration_ms = now().0.saturating_sub(start.0).max(0) as u64;
    Ok(SummaryCall {
        text: response.text.unwrap_or_default(),
        usage: response.usage,
        protocol: response.protocol,
        thinking_level: response.thinking_level,
        duration_ms,
    })
}
