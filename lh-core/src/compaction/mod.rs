mod budget;
mod checkpoint;
mod error;
mod mask;
mod span;
mod span_text;
mod strings;
mod summarize;
mod summary;

pub use budget::{
    DEFAULT_OUTPUT_RESERVE, TAIL_PERCENT, TOOL_RESULT_HEADROOM, reported_context_tokens,
    reserve_tokens, should_compact, tail_budget,
};
pub use checkpoint::{CheckpointFailure, validate_checkpoint};
pub use error::CompactionError;
pub use mask::{KEEP_BOUNDARIES, MASK_MIN_CHARS, MaskPlan, masked_text, plan_mask};
pub use span::{Cut, estimate_entries, select_cut};
pub use span_text::{RESULT_CHAR_LIMIT, summarize_input};
pub use summarize::{SummaryCall, summarize};
pub use summary::{
    CompactionSummaryPayload, decode_summary, encode_summary, render_summary_message,
    summary_instruction,
};