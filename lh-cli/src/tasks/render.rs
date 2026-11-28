use lh_core::{TaskState, TaskSummary};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::strings::{FOOTER_HINT, OUTPUT_EMPTY};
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

#[allow(clippy::too_many_arguments)]
pub fn footer_lines(
    tasks: &[TaskSummary],
    children: &[lh_core::ChildSummary],
    selection: usize,
    focused: bool,
    width: usize,
    max_height: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut all_lines = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        let selected = focused && index == selection;
        let marker = if selected { "› " } else { "  " };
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
        all_lines.push(Line::from(Span::styled(truncate(&text, width), style)));
    }
    for (index, child) in children.iter().enumerate() {
        let index = tasks.len() + index;
        let selected = focused && index == selection;
        let marker = if selected { "› " } else { "  " };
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
        all_lines.push(Line::from(Span::styled(truncate(&text, width), style)));
    }

    let item_budget = if focused {
        max_height.saturating_sub(1).max(1)
    } else {
        max_height.max(1)
    };
    let len = all_lines.len();
    let start = if len <= item_budget {
        0
    } else {
        selection
            .saturating_sub(item_budget / 2)
            .min(len - item_budget)
    };
    let mut visible: Vec<Line<'static>> = all_lines
        .into_iter()
        .skip(start)
        .take(item_budget)
        .collect();
    if focused {
        visible.push(Line::from(Span::styled(
            truncate(&t!(FOOTER_HINT), width),
            Style::default().fg(theme.text_faint),
        )));
    }
    visible
}

pub fn output_lines(
    _task_id: &str,
    output: Option<&str>,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    match output.filter(|text| !text.is_empty()) {
        Some(text) => {
            for line in text.lines() {
                for wrapped in crate::transcript::wrap_line(line, width.max(12)) {
                    lines.push(Line::from(Span::styled(
                        wrapped,
                        Style::default().fg(theme.text),
                    )));
                }
            }
        }
        None => lines.push(Line::from(Span::styled(
            t!(OUTPUT_EMPTY).to_string(),
            Style::default().fg(theme.text_muted),
        ))),
    }
    lines
}
