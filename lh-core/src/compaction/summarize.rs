use tokio_util::sync::CancellationToken;

use crate::{
    prompts::{prompt_text, render_template},
    provider::{
        CHARACTERS_PER_TOKEN, ModelMessage, ModelRequest, Provider, ProviderErrorKind,
        RequestPause, RetryPatience, Usage, complete_answer,
    },
    store::TimestampMs,
};

use super::{error::CompactionError, summary::summary_instruction};

const CONTINUED_SUMMARY: &str = include_str!("../../prompts/compaction/summary_continued.md");
const SMALLEST_PART: usize = 4000;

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
    pub input: &'a str,
    pub instructions: Option<&'a str>,
    pub room: Option<u64>,
    pub patience: RetryPatience,
    pub on_pause: &'a (dyn Fn(RequestPause) + Send + Sync),
    pub cancel: CancellationToken,
}

pub(crate) async fn summarize(
    params: SummarizeRequest<'_>,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<SummaryCall, CompactionError> {
    let instruction = summary_instruction(params.instructions);
    let around_the_records = instruction.chars().count() + CONTINUED_SUMMARY.chars().count();
    let mut room = params.room.map_or(usize::MAX, |tokens| {
        usize::try_from(tokens.saturating_mul(CHARACTERS_PER_TOKEN))
            .unwrap_or(usize::MAX)
            .saturating_sub(around_the_records)
    });
    let mut rest = params.input;
    let mut summary: Option<SummaryCall> = None;
    loop {
        let earlier = summary
            .as_ref()
            .map_or("", |call| first_characters(&call.text, room / 2));
        let largest_part = room
            .saturating_sub(earlier.chars().count())
            .max(SMALLEST_PART);
        let (part, remaining) = split_part(rest, largest_part);
        match summarize_part(&params, &instruction, earlier, part, now).await {
            Ok(call) => {
                let call = match summary {
                    Some(earlier) => earlier.continued_by(call),
                    None => call,
                };
                if remaining.is_empty() {
                    return Ok(call);
                }
                summary = Some(call);
                rest = remaining;
            }
            Err(CompactionError::Provider(error))
                if error.kind == ProviderErrorKind::ContextLengthExceeded
                    && largest_part > SMALLEST_PART =>
            {
                room = earlier.chars().count() + part.chars().count() * 5 / 8;
            }
            Err(error) => return Err(error),
        }
    }
}

impl SummaryCall {
    fn continued_by(self, next: Self) -> Self {
        Self {
            usage: match (self.usage, next.usage) {
                (Some(earlier), Some(later)) => Some(earlier.plus(later)),
                (earlier, later) => earlier.or(later),
            },
            duration_ms: self.duration_ms + next.duration_ms,
            ..next
        }
    }
}

fn first_characters(text: &str, most: usize) -> &str {
    text.char_indices()
        .nth(most)
        .and_then(|(end, _)| text.get(..end))
        .unwrap_or(text)
}

fn split_part(text: &str, largest_part: usize) -> (&str, &str) {
    let length = text.chars().count();
    let equal_part = length.div_ceil(length.div_ceil(largest_part).max(1));
    let Some((end, _)) = text.char_indices().nth(equal_part) else {
        return (text, "");
    };
    let (part, _) = text.split_at(end);
    let part = part
        .rfind("\n\n")
        .filter(|record_end| *record_end >= end / 2)
        .and_then(|record_end| part.get(..record_end))
        .unwrap_or(part);
    (
        part,
        text.get(part.len()..).unwrap_or_default().trim_start(),
    )
}

async fn summarize_part(
    params: &SummarizeRequest<'_>,
    instruction: &str,
    earlier: &str,
    records: &str,
    now: &mut (dyn FnMut() -> TimestampMs + Send),
) -> Result<SummaryCall, CompactionError> {
    let text = if earlier.is_empty() {
        records.to_owned()
    } else {
        render_template(
            prompt_text(CONTINUED_SUMMARY),
            &[("summary", earlier), ("records", records)],
        )
    };
    let request = ModelRequest {
        model: params.model.to_owned(),
        system: vec![instruction.to_owned()],
        messages: vec![ModelMessage::User { text }],
        tools: Vec::new(),
        patience: params.patience,
        ..Default::default()
    };
    let start = now();
    let response = complete_answer(
        params.provider,
        &request,
        params.on_pause,
        params.cancel.clone(),
    )
    .await?;
    let duration_ms = now().0.saturating_sub(start.0).max(0) as u64;
    Ok(SummaryCall {
        text: response.text.unwrap_or_default(),
        usage: response.usage,
        protocol: response.protocol,
        thinking_level: response.thinking_level,
        duration_ms,
    })
}
