//! Pure notification text: the message a finished or stalled background task
//! admits to the session. Model-facing and single-locale, so the request
//! prefix stays stable. Every notice opens with a fixed marker the frontend
//! recognizes to render it as harness narration rather than user speech.

use rust_i18n::t;

use super::strings::{
    FULL_OUTPUT, LAST_OUTPUT, NOTIFICATION_BACKGROUND, NOTIFICATION_MONITOR, NOTIFICATION_STALLED,
    STALL_HINT, STATUS_COMPLETED_EXIT, STATUS_FAILED_EXIT, STATUS_SIGNALED, STATUS_STOPPED,
    STATUS_TIMED_OUT, STATUS_UNKNOWN, TAIL_EMPTY,
};
use crate::{session_events::TaskDisposition, tools::RawExit};

const BACKGROUND_MARKER: &str = "Background task ";
const MONITOR_MARKER: &str = "Monitor ";
const TAIL_LINES: usize = 20;
const TAIL_BYTES: usize = 2048;

/// Whether a transcript message is a task notification the harness admitted,
/// so the frontend renders it as a system notice on reload as well as live.
pub fn is_task_notification(text: &str) -> bool {
    text.starts_with(BACKGROUND_MARKER) || text.starts_with(MONITOR_MARKER)
}

/// The bounded tail a notification carries: the last lines, lossily rendered,
/// capped so a chatty task cannot flood the next request.
pub fn bounded_tail(window: &[u8]) -> String {
    let text = String::from_utf8_lossy(window);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(TAIL_LINES);
    let mut tail = lines[start..].join("\n");
    if tail.len() > TAIL_BYTES {
        let mut cut = tail.len() - TAIL_BYTES;
        while !tail.is_char_boundary(cut) {
            cut += 1;
        }
        tail = tail[cut..].to_owned();
    }
    tail
}

fn status_clause(exit: &RawExit) -> String {
    match exit {
        RawExit::Exited { code: 0 } => t!(STATUS_COMPLETED_EXIT, exit_code = 0).to_string(),
        RawExit::Exited { code } => t!(STATUS_FAILED_EXIT, exit_code = code).to_string(),
        RawExit::TimedOut { seconds } => t!(STATUS_TIMED_OUT, seconds = seconds).to_string(),
        RawExit::Signaled { signal } => t!(STATUS_SIGNALED, signal = signal).to_string(),
        RawExit::Interrupted { .. } => t!(STATUS_STOPPED).to_string(),
        _ => t!(STATUS_UNKNOWN).to_string(),
    }
}

/// The completion notice for a task that ended on its own (or was stopped).
pub fn completion_notification(
    task_id: &str,
    label: &str,
    disposition: TaskDisposition,
    exit: &RawExit,
    window: &[u8],
    output_path: Option<&str>,
) -> String {
    let status = status_clause(exit);
    let header = match disposition {
        TaskDisposition::Background => t!(
            NOTIFICATION_BACKGROUND,
            task_id = task_id,
            status = status.as_str(),
            label = label
        ),
        TaskDisposition::Monitor => t!(
            NOTIFICATION_MONITOR,
            task_id = task_id,
            status = status.as_str(),
            label = label
        ),
    }
    .to_string();
    let tail = bounded_tail(window);
    let body = if tail.is_empty() {
        t!(TAIL_EMPTY).to_string()
    } else {
        tail
    };
    let mut text = format!("{header}\n{}\n{body}", t!(LAST_OUTPUT));
    if let Some(path) = output_path {
        text.push_str(&format!("\n{}", t!(FULL_OUTPUT, path = path)));
    }
    text
}

/// The advisory stall notice: the task keeps running; the model is told it
/// appears to be waiting for input.
pub fn stall_notification(task_id: &str, label: &str, window: &[u8]) -> String {
    let header = t!(NOTIFICATION_STALLED, task_id = task_id, label = label).to_string();
    let tail = bounded_tail(window);
    let body = if tail.is_empty() {
        t!(TAIL_EMPTY).to_string()
    } else {
        tail
    };
    format!(
        "{header}\n{}\n{body}\n{}",
        t!(LAST_OUTPUT),
        t!(STALL_HINT)
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_completed_notice_carries_id_status_tail_and_path() {
        let text = completion_notification(
            "task-7",
            "cargo test",
            TaskDisposition::Background,
            &RawExit::Exited { code: 0 },
            b"test result: ok\n",
            Some(".agents/sessions/s1/bash-7.log"),
        );
        assert!(text.starts_with("Background task task-7 completed (exit 0): cargo test"));
        assert!(text.contains("Last output:\ntest result: ok"));
        assert!(text.contains("Full output: .agents/sessions/s1/bash-7.log"));
        assert!(is_task_notification(&text));
    }

    #[test]
    fn a_monitor_notice_uses_the_monitor_marker() {
        let text = completion_notification(
            "task-9",
            "dev server",
            TaskDisposition::Monitor,
            &RawExit::Exited { code: 1 },
            b"",
            None,
        );
        assert!(text.starts_with("Monitor task-9 failed (exit 1): dev server"));
        assert!(text.contains("(no output yet)"));
        assert!(is_task_notification(&text));
    }

    #[test]
    fn a_stall_notice_is_advisory_and_marked() {
        let text = stall_notification("task-7", "installer", b"Install? (y/n)");
        assert!(text.starts_with("Background task task-7 appears to be waiting for input: installer"));
        assert!(text.contains("Install? (y/n)"));
        assert!(text.contains("interactive prompt"));
        assert!(is_task_notification(&text));
        assert!(!is_task_notification("hello from the user"));
    }

    #[test]
    fn the_tail_is_bounded_to_the_last_lines_and_bytes() {
        let many: String = (0..100).map(|n| format!("line {n}\n")).collect();
        let tail = bounded_tail(many.as_bytes());
        assert_eq!(tail.lines().count(), TAIL_LINES);
        assert!(tail.ends_with("line 99"));
        let giant = "x".repeat(10_000);
        assert!(bounded_tail(giant.as_bytes()).len() <= TAIL_BYTES);
    }
}