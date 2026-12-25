use lh_core::api::session::ToolOutcome;
use rust_i18n::t;

use super::{ToolRenderSpec, format::format_duration};
use crate::{
    diff,
    theme::Theme,
    transcript::strings::{
        BACKGROUND, LINE_COUNT, MASKED, ONE_LINE, RUNNING, STATUS_COMPLETED, STATUS_EXITED,
        STATUS_FAILED, STATUS_INTERRUPTED, STATUS_REJECTED, STATUS_SIGNALED, STATUS_TIMED_OUT,
        STATUS_UNKNOWN,
    },
    ui::glyphs,
};

const NOTEWORTHY_DURATION_MS: u64 = 1000;
const BRIEF_LINES: usize = 3;
const BRIEF_ANSWER_LINES: usize = 8;

pub(in crate::transcript) fn outcome_label(outcome: Option<ToolOutcome>) -> String {
    match outcome {
        None => t!(RUNNING),
        Some(ToolOutcome::Running) => t!(BACKGROUND),
        Some(ToolOutcome::Completed | ToolOutcome::Exited { code: 0 }) => t!(STATUS_COMPLETED),
        Some(ToolOutcome::Exited { code }) => t!(STATUS_EXITED, code = code),
        Some(ToolOutcome::TimedOut { .. }) => t!(STATUS_TIMED_OUT),
        Some(ToolOutcome::Signaled { signal }) => t!(STATUS_SIGNALED, signal = signal),
        Some(ToolOutcome::Failed) => t!(STATUS_FAILED),
        Some(ToolOutcome::Rejected) => t!(STATUS_REJECTED),
        Some(ToolOutcome::Interrupted) => t!(STATUS_INTERRUPTED),
        Some(ToolOutcome::Unknown) => t!(STATUS_UNKNOWN),
    }
    .to_string()
}

pub fn finished_outcome_glyph(
    outcome: ToolOutcome,
    theme: &Theme,
) -> (&'static str, ratatui::style::Color) {
    match outcome {
        ToolOutcome::Running => (glyphs::BACKGROUND, theme.text_muted),
        finished if finished.succeeded() => (glyphs::OK, theme.success),
        ToolOutcome::Rejected => (glyphs::FAIL, theme.warning),
        ToolOutcome::Interrupted => (glyphs::INTERRUPTED, theme.warning),
        ToolOutcome::Unknown => (glyphs::INFO, theme.text_muted),
        _ => (glyphs::FAIL, theme.error),
    }
}

pub(super) fn outcome_glyph(
    outcome: Option<ToolOutcome>,
    theme: &Theme,
    tick: u64,
) -> (&'static str, ratatui::style::Color) {
    match outcome {
        None => (
            glyphs::SPINNER_FRAMES
                .get((tick as usize / 2) % glyphs::SPINNER_FRAMES.len())
                .copied()
                .unwrap_or("⠋"),
            theme.accent,
        ),
        Some(outcome) => finished_outcome_glyph(outcome, theme),
    }
}

pub(super) fn header_details(spec: &ToolRenderSpec<'_>) -> String {
    let label = match spec.outcome {
        Some(ToolOutcome::Failed | ToolOutcome::Rejected) => None,
        Some(outcome) if outcome.succeeded() => None,
        outcome => Some(outcome_label(outcome)),
    };
    let size = (spec.brief_mode && has_hidden_result(spec))
        .then(|| spec.output.map(result_size))
        .flatten();
    let duration = spec
        .duration_ms
        .filter(|duration| !spec.brief_mode || *duration >= NOTEWORTHY_DURATION_MS)
        .map(format_duration);
    let masked = spec.masked.then(|| t!(MASKED).to_string());
    [label, size, duration, masked]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(super) fn brief_result_lines<'a>(spec: &ToolRenderSpec<'a>) -> Vec<&'a str> {
    let lines = spec
        .output
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>();
    match spec.outcome {
        Some(ToolOutcome::Completed) if spec.tool_name == "ask" => {
            lines.into_iter().take(BRIEF_ANSWER_LINES).collect()
        }
        Some(ToolOutcome::Failed) if spec.tool_name == "subagent" => {
            lines.into_iter().take(1).collect()
        }
        Some(ToolOutcome::Failed | ToolOutcome::Rejected) => {
            lines.into_iter().take(BRIEF_LINES).collect()
        }
        Some(
            ToolOutcome::Exited { code: 1.. | ..=-1 }
            | ToolOutcome::TimedOut { .. }
            | ToolOutcome::Signaled { .. },
        ) => last_lines(&lines, BRIEF_LINES),
        _ => Vec::new(),
    }
}

pub(super) fn last_lines<'a>(lines: &[&'a str], count: usize) -> Vec<&'a str> {
    lines
        .get(lines.len().saturating_sub(count)..)
        .unwrap_or_default()
        .to_vec()
}

fn has_hidden_result(spec: &ToolRenderSpec<'_>) -> bool {
    !matches!(spec.outcome, None | Some(ToolOutcome::Running))
        && spec.output.is_some_and(|output| {
            output
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count()
                > brief_result_lines(spec).len()
        })
}

fn result_size(output: &str) -> String {
    if diff::is_unified_diff(output) {
        let (added, removed) = diff::parse(output).changed_lines();
        return format!("+{added} -{removed}");
    }
    line_count_label(output.lines().count())
}

pub(in crate::transcript) fn line_count_label(count: usize) -> String {
    if count == 1 {
        t!(ONE_LINE).to_string()
    } else {
        t!(LINE_COUNT, count = count).to_string()
    }
}
