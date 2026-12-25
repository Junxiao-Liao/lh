use rust_i18n::t;

use super::registry::TaskStop;
use super::strings::{
    FULL_OUTPUT, LAST_OUTPUT, NOTIFICATION_BACKGROUND, NOTIFICATION_MONITOR, NOTIFICATION_STALLED,
    STALL_HINT, STATUS_COMPLETED_EXIT, STATUS_FAILED_EXIT, STATUS_NOT_STARTED, STATUS_SIGNALED,
    STATUS_STOPPED, STATUS_STOPPED_BY_USER, STATUS_TIMED_OUT, STATUS_UNKNOWN, TAIL_EMPTY,
};
use crate::{
    session_events::{SessionNotice, TaskDisposition},
    tools::RawExit,
};

const BACKGROUND_MARKER: &str = "Background task ";
const MONITOR_MARKER: &str = "Monitor ";
const EXCERPT_LINES: usize = 3;
const TAIL_LINES: usize = 20;
const TAIL_BYTES: usize = 2048;

pub(crate) fn task_notice(text: &str) -> Option<SessionNotice> {
    let (header, body) = text.split_once('\n')?;
    let title = [BACKGROUND_MARKER, MONITOR_MARKER]
        .into_iter()
        .find_map(|marker| {
            let (_task_id, status) = header.strip_prefix(marker)?.split_once(' ')?;
            Some(format!("{marker}{status}"))
        })?;
    let output = body.strip_prefix(t!(LAST_OUTPUT).as_ref())?.trim_start();
    let full_output = t!(FULL_OUTPUT, path = "").to_string();
    let lines = output
        .lines()
        .take_while(|line| !line.starts_with(&full_output))
        .collect::<Vec<_>>();
    let excerpt = lines
        .get(lines.len().saturating_sub(EXCERPT_LINES)..)
        .unwrap_or_default()
        .join("\n");
    Some(SessionNotice {
        title,
        excerpt,
        body: output.to_owned(),
    })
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

pub(super) fn end_status(exit: &RawExit, stop: Option<TaskStop>) -> String {
    if stop == Some(TaskStop::ByUser) {
        return t!(STATUS_STOPPED_BY_USER).to_string();
    }
    match exit {
        RawExit::Exited { code: 0 } => t!(STATUS_COMPLETED_EXIT, exit_code = 0).to_string(),
        RawExit::Exited { code } => t!(STATUS_FAILED_EXIT, exit_code = code).to_string(),
        RawExit::TimedOut { seconds } => t!(STATUS_TIMED_OUT, seconds = seconds).to_string(),
        RawExit::Signaled { signal } => t!(STATUS_SIGNALED, signal = signal).to_string(),
        RawExit::Interrupted { .. } => t!(STATUS_STOPPED).to_string(),
        RawExit::SpawnFailed { source } => {
            t!(STATUS_NOT_STARTED, reason = source.to_string()).to_string()
        }
        RawExit::Denied { reason } => t!(STATUS_NOT_STARTED, reason = reason.as_str()).to_string(),
        RawExit::Unobserved => t!(STATUS_UNKNOWN).to_string(),
    }
}

pub(super) fn completion_notification(
    task_id: &str,
    label: &str,
    disposition: TaskDisposition,
    status: &str,
    window: &[u8],
    output_path: Option<&str>,
) -> String {
    let header = match disposition {
        TaskDisposition::Background => t!(
            NOTIFICATION_BACKGROUND,
            task_id = task_id,
            status = status,
            label = label
        ),
        TaskDisposition::Monitor => t!(
            NOTIFICATION_MONITOR,
            task_id = task_id,
            status = status,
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
