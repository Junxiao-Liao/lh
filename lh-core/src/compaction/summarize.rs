//! The auxiliary summary call: one provider request over the serialized span,
//! attributed as its own request usage. Time passes explicitly.

use crate::{
    provider::{ModelMessage, ModelRequest, Provider, Usage},
    store::TimestampMs,
};

use super::{error::CompactionError, summary::summary_instruction};

pub struct SummaryCall {
    pub text: String,
    pub usage: Option<Usage>,
    pub duration_ms: u64,
}

pub async fn summarize(
    provider: &dyn Provider,
    model: &str,
    thinking: f64,
    input: &str,
    instructions: Option<&str>,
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
    };
    let start = now();
    let response = provider.complete(&request).await?;
    let duration_ms = now().0.saturating_sub(start.0).max(0) as u64;
    Ok(SummaryCall {
        text: response.text.unwrap_or_default(),
        usage: response.usage,
        duration_ms,
    })
}