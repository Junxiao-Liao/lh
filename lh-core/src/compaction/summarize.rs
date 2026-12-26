use tokio_util::sync::CancellationToken;

use crate::{
    provider::{ModelMessage, ModelRequest, Provider, RetryPatience, Usage, complete_answer},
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

pub(crate) struct SummarizeRequest<'a> {
    pub provider: &'a dyn Provider,
    pub model: &'a str,
    pub thinking: f64,
    pub input: &'a str,
    pub instructions: Option<&'a str>,
    pub cancel: CancellationToken,
}

pub(crate) async fn summarize(
    params: SummarizeRequest<'_>,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<SummaryCall, CompactionError> {
    let request = ModelRequest {
        model: params.model.to_owned(),
        system: vec![summary_instruction(params.instructions)],
        messages: vec![ModelMessage::User {
            text: params.input.to_owned(),
        }],
        tools: Vec::new(),
        thinking: params.thinking,
        patience: RetryPatience::Brief,
        ..Default::default()
    };
    let start = now();
    let response = complete_answer(params.provider, &request, &|_| {}, params.cancel).await?;
    let duration_ms = now().0.saturating_sub(start.0).max(0) as u64;
    Ok(SummaryCall {
        text: response.text.unwrap_or_default(),
        usage: response.usage,
        protocol: response.protocol,
        thinking_level: response.thinking_level,
        duration_ms,
    })
}
