mod branch_context;
mod budget;
mod checkpoint;
mod error;
mod keys;
mod mask;
mod span;
mod span_text;
mod strings;
mod summarize;
mod summary;

pub use branch_context::plan_branch_mask;
pub(crate) use budget::{room_for_input, tail_budget};
pub(crate) use checkpoint::validate_checkpoint;
pub(crate) use error::CompactionError;
pub(crate) use keys::{FallbackContextWindowKey, config_keys};
pub(crate) use mask::MASK_MIN_CHARS;
pub use mask::MaskPlan;
pub(crate) use mask::plan_mask;
pub(crate) use span::{estimate_entries, step_starts, tail_start};
pub(crate) use span_text::summarize_input;
pub(crate) use summarize::{SummarizeRequest, summarize};
pub(crate) use summary::CompactionSummaryPayload;
pub(crate) use summary::{
    asks_for_ultracode, decode_summary, encode_summary, render_summary_message,
};
