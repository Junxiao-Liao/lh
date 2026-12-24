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

pub fn is_task_notification(text: &str) -> bool {
    text.starts_with(BACKGROUND_MARKER) || text.starts_with(MONITOR_MARKER)
}

pub(super) fn bounded_tail(window: &[u8]) -> String {
    let text = String::from_utf8_lossy(window);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(TAIL_LINES);
    let mut tail = lines.get(start..).unwrap_or_default().join("\n");
    if tail.len() > TAIL_BYTES {
        let mut cut = tail.len() - TAIL_BYTES;
        while !tail.is_char_boundary(cut) {
            cut += 1;
        }
        tail = tail.get(cut..).unwrap_or_default().to_owned();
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

pub(super) fn completion_notification(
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

pub(super) fn stall_notification(task_id: &str, label: &str, window: &[u8]) -> String {
    let header = t!(NOTIFICATION_STALLED, task_id = task_id, label = label).to_string();
    let tail = bounded_tail(window);
    let body = if tail.is_empty() {
        t!(TAIL_EMPTY).to_string()
    } else {
        tail
    };
    format!("{header}\n{}\n{body}\n{}", t!(LAST_OUTPUT), t!(STALL_HINT))
}
