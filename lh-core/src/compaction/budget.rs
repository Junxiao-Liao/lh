pub(super) const DEFAULT_OUTPUT_RESERVE: u64 = 8192;
pub(super) const TOOL_RESULT_HEADROOM: u64 = 4096;
pub(super) const TAIL_PERCENT: u64 = 20;

pub(super) fn reserve_tokens(window: u64, output_limit: Option<u64>) -> u64 {
    output_limit.unwrap_or(DEFAULT_OUTPUT_RESERVE.min(window / 4))
        + TOOL_RESULT_HEADROOM.min(window / 8)
}

pub(crate) fn should_compact(
    context_tokens: u64,
    window: Option<u64>,
    output_limit: Option<u64>,
) -> bool {
    match window {
        Some(window) => {
            context_tokens > window.saturating_sub(reserve_tokens(window, output_limit))
        }
        None => false,
    }
}

pub(crate) fn tail_budget(window: u64) -> u64 {
    window * TAIL_PERCENT / 100
}
