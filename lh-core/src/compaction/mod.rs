mod budget;
mod checkpoint;
mod error;
mod mask;
mod span;
mod span_text;
mod strings;
mod summarize;
mod summary;

pub use budget::{reported_context_tokens, should_compact, tail_budget};
pub use checkpoint::validate_checkpoint;
pub use error::CompactionError;
pub use mask::{MaskPlan, masked_text, plan_mask};
pub use span::{estimate_entries, select_cut};
pub use span_text::summarize_input;
pub use summarize::summarize;
pub use summary::{CompactionSummaryPayload, decode_summary, encode_summary, render_summary_message};