//! The stall watchdog's pure rules: which tails look like an interactive
//! prompt, how often to check, and when a stalled task earns a notice. The
//! patterns follow the studied LocalShellTask watchdog (claude-code-rev
//! `src/tasks/LocalShellTask`): a notice fires only when output has stopped
//! growing for the threshold AND the last line looks like a prompt, so a
//! merely slow build stays silent. Monitors are exempt.

use std::time::Duration;

use crate::session_events::TaskDisposition;

/// The last-line prompt shapes the reference watchdog gates on, matched
/// case-insensitively without a regex dependency.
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

const QUESTION_STARTERS: &[&str] = &[
    "do you",
    "would you",
    "shall i",
    "are you sure",
    "ready to",
];

/// Whether the tail's last non-empty line looks like a prompt waiting for
/// keyboard input.
pub fn looks_like_prompt(tail: &str) -> bool {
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
    if PROMPT_MARKERS.iter().any(|marker| last_line.contains(marker)) {
        return true;
    }
    last_line.ends_with('?')
        && QUESTION_STARTERS
            .iter()
            .any(|starter| last_line.contains(starter))
}

/// The check interval derived from the stall threshold: frequent enough to
/// catch a prompt soon after the threshold, bounded so a long threshold does
/// not poll tightly. The reference uses a 5s interval against a 45s threshold.
pub fn watchdog_interval(threshold: Duration) -> Duration {
    let ninth = threshold / 9;
    ninth.clamp(Duration::from_millis(100), Duration::from_secs(5))
}

/// Whether a running task earns its one stall notice now: output idle past the
/// threshold, a prompt-like tail, not a monitor, and not already notified.
pub fn earns_stall_notice(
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn prompt_shapes_are_recognized_on_the_last_line() {
        assert!(looks_like_prompt("Install packages? (y/n)"));
        assert!(looks_like_prompt("Proceed? [Y/n]"));
        assert!(looks_like_prompt("Continue? (yes/no)"));
        assert!(looks_like_prompt("Press Enter to continue"));
        assert!(looks_like_prompt("Press any key"));
        assert!(looks_like_prompt("Overwrite?"));
        assert!(looks_like_prompt("Do you want to continue?"));
        assert!(looks_like_prompt("Are you sure you wish to proceed?"));
        assert!(looks_like_prompt("build log\nWould you like to retry?"));
    }

    #[test]
    fn a_slow_non_prompt_tail_stays_silent() {
        assert!(!looks_like_prompt("compiling crate 42 of 300"));
        assert!(!looks_like_prompt(""));
        assert!(!looks_like_prompt("   \n  "));
        assert!(!looks_like_prompt("what is this?"));
        assert!(!looks_like_prompt("Do you know the way"));
    }

    #[test]
    fn the_interval_tracks_the_threshold_within_bounds() {
        assert_eq!(
            watchdog_interval(Duration::from_secs(45)),
            Duration::from_secs(5)
        );
        assert_eq!(
            watchdog_interval(Duration::from_secs(1)),
            Duration::from_nanos(111_111_111)
        );
        assert_eq!(
            watchdog_interval(Duration::from_millis(10)),
            Duration::from_millis(100)
        );
    }

    #[test]
    fn a_notice_needs_idle_prompt_background_and_no_prior_notice() {
        let threshold = Duration::from_secs(45);
        let idle = Duration::from_secs(46);
        assert!(earns_stall_notice(
            TaskDisposition::Background,
            idle,
            threshold,
            "(y/n)",
            false
        ));
        assert!(!earns_stall_notice(
            TaskDisposition::Monitor,
            idle,
            threshold,
            "(y/n)",
            false
        ));
        assert!(!earns_stall_notice(
            TaskDisposition::Background,
            idle,
            threshold,
            "(y/n)",
            true
        ));
        assert!(!earns_stall_notice(
            TaskDisposition::Background,
            Duration::from_secs(10),
            threshold,
            "(y/n)",
            false
        ));
        assert!(!earns_stall_notice(
            TaskDisposition::Background,
            idle,
            threshold,
            "compiling",
            false
        ));
    }
}