//! The notification decision: opt-in, suppressed while the terminal is
//! focused, and rate-limited so repeats do not spam. Pure; time is passed in.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    ActionRequired,
    TurnComplete,
}

pub const MIN_INTERVAL_MS: u64 = 3000;

pub fn should_notify(
    enabled: bool,
    focused: bool,
    last_notified_ms: Option<u64>,
    now_ms: u64,
) -> bool {
    if !enabled || focused {
        return false;
    }
    match last_notified_ms {
        Some(last) => now_ms.saturating_sub(last) >= MIN_INTERVAL_MS,
        None => true,
    }
}