use crate::provider::Usage;

pub const DEFAULT_OUTPUT_RESERVE: u64 = 8192;
pub const TOOL_RESULT_HEADROOM: u64 = 4096;
pub const TAIL_PERCENT: u64 = 20;

pub fn reserve_tokens(output_limit: Option<u64>) -> u64 {
    output_limit.unwrap_or(DEFAULT_OUTPUT_RESERVE) + TOOL_RESULT_HEADROOM
}

pub fn should_compact(context_tokens: u64, window: Option<u64>, output_limit: Option<u64>) -> bool {
    match window {
        Some(window) => context_tokens > window.saturating_sub(reserve_tokens(output_limit)),
        None => false,
    }
}

pub fn tail_budget(window: u64) -> u64 {
    window * TAIL_PERCENT / 100
}

pub fn reported_context_tokens(usage: Usage) -> u64 {
    usage.total_input() + usage.output
}
