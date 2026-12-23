use std::time::Duration;

use crate::session_events::TaskDisposition;

const PROMPT_MARKERS: &[&str] = &[
    "(y/n)",
    "[y/n]",
    "(yes/no)",
    "[yes/no]",
    "press enter",
    "press any key",
    "continue?",
    "overwrite?",
];

const QUESTION_STARTERS: &[&str] = &["do you", "would you", "shall i", "are you sure", "ready to"];

pub(super) fn looks_like_prompt(tail: &str) -> bool {
    let last_line = tail
        .trim_end()
        .lines()
        .next_back()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if last_line.is_empty() {
        return false;
    }
    if PROMPT_MARKERS
        .iter()
        .any(|marker| last_line.contains(marker))
    {
        return true;
    }
    last_line.ends_with('?')
        && QUESTION_STARTERS
            .iter()
            .any(|starter| last_line.contains(starter))
}

pub(super) fn watchdog_interval(threshold: Duration) -> Duration {
    let ninth = threshold / 9;
    ninth.clamp(Duration::from_millis(100), Duration::from_secs(5))
}

pub(super) fn earns_stall_notice(
    disposition: TaskDisposition,
    idle: Duration,
    threshold: Duration,
    tail: &str,
    already_notified: bool,
) -> bool {
    disposition == TaskDisposition::Background
        && !already_notified
        && idle >= threshold
        && looks_like_prompt(tail)
}
