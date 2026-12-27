const DEFAULT_OUTPUT_RESERVE: u64 = 8192;
const TOOL_RESULT_HEADROOM: u64 = 4096;
const TAIL_PERCENT: u64 = 20;

pub(crate) fn room_for_input(window: u64, output_limit: Option<u64>) -> u64 {
    let reserve = output_limit.unwrap_or_else(|| DEFAULT_OUTPUT_RESERVE.min(window / 4))
        + TOOL_RESULT_HEADROOM.min(window / 8);
    window.saturating_sub(reserve)
}

pub(crate) fn tail_budget(window: u64) -> u64 {
    window * TAIL_PERCENT / 100
}
