mod budget;
mod checkpoint;
mod error;
mod mask;
mod span;
mod span_text;
mod strings;
mod summarize;
mod summary;

pub(crate) use budget::{reported_context_tokens, should_compact, tail_budget};
pub(crate) use checkpoint::validate_checkpoint;
pub(crate) use error::CompactionError;
pub use mask::{MaskPlan, plan_mask};
pub(crate) use span::{estimate_entries, select_cut};
pub(crate) use span_text::summarize_input;
pub(crate) use summarize::{SummarizeRequest, summarize};
pub(crate) use summary::CompactionSummaryPayload;
pub(crate) use summary::{decode_summary, encode_summary, render_summary_message};
