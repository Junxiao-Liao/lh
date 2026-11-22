//! Task footer and expanded-output rendering. The footer lists active tasks
//! one line each, dropping the label before the status on narrow terminals;
//! the expanded view shows a task's recent output read-only.

use lh_core::{TaskState, TaskSummary};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::strings::{FOOTER_HINT, OUTPUT_EMPTY, OUTPUT_HINT, OUTPUT_TITLE};
use crate::theme::Theme;

fn truncate(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let mut result = String::new();
    let mut used = 0;
    for character in text.chars() {
        let char_width = unicode_width::UnicodeWidthChar::width(character).unwrap_or(0);
        if used + char_width > width.saturating_sub(1) {
            break;
        }
        result.push(character);
        used += char_width;
    }
    result.push('…');
    result
}

fn status_color(state: TaskState, theme: &Theme) -> ratatui::style::Color {
    match state {
        TaskState::Running => theme.accent,
        TaskState::Queued => theme.text_muted,
        TaskState::Completed => theme.success,
        TaskState::Failed => theme.error,
        TaskState::Interrupted => theme.warning,
        TaskState::Unknown => theme.text_muted,
    }
}

fn status_glyph(state: TaskState) -> &'static str {
    match state {
        TaskState::Running => "⧖",
        TaskState::Queued => "…",
        TaskState::Completed => "✓",
        TaskState::Failed => "✗",
        TaskState::Interrupted => "■",
        TaskState::Unknown => "?",
    }
}

/// The footer field below the composer: one line per active task, then one
/// per child run; the selection spans both groups, tasks first.
pub fn footer_lines(
    tasks: &[TaskSummary],
    children: &[lh_core::ChildSummary],
    selection: usize,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        let selected = focused && index == selection;
        let marker = if selected { "> " } else { "  " };
        let glyph = status_glyph(task.state);
        let color = status_color(task.state, theme);
        let text = if width < 40 {
            format!("{marker}{glyph} {}", task.state.as_str())
        } else {
            let label_width = width.saturating_sub(8);
            format!(
                "{marker}{glyph} {} · {}",
                truncate(&task.label, label_width),
                task.state.as_str()
            )
        };
        let style = if selected {
            Style::default().fg(color).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(color)
        };
        lines.push(Line::from(Span::styled(truncate(&text, width), style)));
    }
    for (index, child) in children.iter().enumerate() {
        let index = tasks.len() + index;
        let selected = focused && index == selection;
        let marker = if selected { "> " } else { "  " };
        let glyph = status_glyph(child.state);
        let color = status_color(child.state, theme);
        let text = if width < 40 {
            format!("{marker}{glyph} {}", child.state.as_str())
        } else {
            let label_width = width.saturating_sub(8);
            format!(
                "{marker}{glyph} {} · {} · {}",
                child.agent,
                truncate(&child.label, label_width),
                child.state.as_str()
            )
        };
        let style = if selected {
            Style::default().fg(color).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(color)
        };
        lines.push(Line::from(Span::styled(truncate(&text, width), style)));
    }
    if focused {
        lines.push(Line::from(Span::styled(
            truncate(&t!(FOOTER_HINT), width),
            Style::default().fg(theme.text_faint),
        )));
    }
    lines
}

/// The expanded read-only output view for one task.
pub fn output_lines(
    task_id: &str,
    output: Option<&str>,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(Span::styled(
        truncate(&t!(OUTPUT_TITLE, task_id = task_id), width),
        Style::default().fg(theme.accent).add_modifier(Modifier::BOLD),
    ))];
    match output.filter(|text| !text.is_empty()) {
        Some(text) => {
            for line in text.lines() {
                lines.push(Line::from(Span::styled(
                    truncate(&format!("  {line}"), width),
                    Style::default().fg(theme.text),
                )));
            }
        }
        None => lines.push(Line::from(Span::styled(
            t!(OUTPUT_EMPTY).to_string(),
            Style::default().fg(theme.text_muted),
        ))),
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        truncate(&t!(OUTPUT_HINT), width),
        Style::default().fg(theme.text_faint),
    )));
    lines
}