use lh_core::{TaskState, TaskSummary};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::strings::OUTPUT_EMPTY;
use crate::{
    theme::Theme,
    ui::{
        KeyHint,
        glyphs::{CONTENT_GUTTER, EMPTY_GUTTER, FAIL, FOCUS_GUTTER, INFO, OK, WARN},
        render_action_bar, truncate_ellipsis,
    },
};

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
        TaskState::Running => "⠋",
        TaskState::Queued => INFO,
        TaskState::Completed => OK,
        TaskState::Failed => FAIL,
        TaskState::Interrupted => WARN,
        TaskState::Unknown => INFO,
    }
}

fn render_task_row(
    selected: bool,
    state: TaskState,
    prefix_tag: Option<&str>,
    label: &str,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let color = status_color(state, theme);
    let glyph = status_glyph(state);
    let marker = if selected { FOCUS_GUTTER } else { EMPTY_GUTTER };
    let marker_style = if selected {
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    };
    let glyph_style = Style::default().fg(color).add_modifier(Modifier::BOLD);
    let label_style = if selected {
        Style::default()
            .fg(theme.text_strong)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(theme.text)
    };
    let state_text = state.as_str();

    if width < 40 {
        let mut spans = vec![
            Span::styled(marker, marker_style),
            Span::styled(format!("{glyph} "), glyph_style),
            Span::styled(
                truncate_ellipsis(state_text, width.saturating_sub(4)),
                Style::default().fg(theme.text_muted),
            ),
        ];
        if let Some(tag) = prefix_tag
            && width >= 24
        {
            spans.push(Span::raw("  "));
            spans.push(Span::styled(
                truncate_ellipsis(tag, width.saturating_sub(14)),
                Style::default().fg(theme.text_faint),
            ));
        }
        return Line::from(spans);
    }

    let state_w = state_text.width();
    let tag_text = prefix_tag.map(|tag| format!("{tag}  ")).unwrap_or_default();
    let fixed_w = marker.width() + glyph.width() + 1 + tag_text.width() + 2 + state_w;
    let label_budget = width.saturating_sub(fixed_w).max(6);
    let fitted_label = truncate_ellipsis(label, label_budget);

    let mut spans = vec![
        Span::styled(marker, marker_style),
        Span::styled(format!("{glyph} "), glyph_style),
    ];
    if !tag_text.is_empty() {
        spans.push(Span::styled(tag_text, Style::default().fg(theme.text_faint)));
    }
    spans.push(Span::styled(fitted_label, label_style));
    spans.push(Span::raw("  "));
    spans.push(Span::styled(
        state_text.to_owned(),
        Style::default().fg(theme.text_muted),
    ));
    Line::from(spans)
}

pub struct RenderedFooter {
    pub lines: Vec<Line<'static>>,
    pub rows: Vec<(usize, usize)>,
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
) -> RenderedFooter {
    let mut all_lines = Vec::new();
    for (index, task) in tasks.iter().enumerate() {
        let selected = focused && index == selection;
        all_lines.push((
            index,
            render_task_row(selected, task.state, None, &task.label, width, theme),
        ));
    }
    for (index, child) in children.iter().enumerate() {
        let index = tasks.len() + index;
        let selected = focused && index == selection;
        all_lines.push((
            index,
            render_task_row(
                selected,
                child.state,
                Some(&child.agent),
                &child.label,
                width,
                theme,
            ),
        ));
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
    let visible_items: Vec<(usize, Line<'static>)> = all_lines
        .into_iter()
        .skip(start)
        .take(item_budget)
        .collect();
    let rows = visible_items
        .iter()
        .enumerate()
        .map(|(row, (index, _))| (row, *index))
        .collect();
    let mut visible: Vec<Line<'static>> = visible_items
        .into_iter()
        .map(|(_, line)| line)
        .collect();
    if focused {
        let hints = [
            KeyHint {
                key: "enter",
                label: "expand",
            },
            KeyHint {
                key: "esc",
                label: "return",
            },
        ];
        visible.push(render_action_bar(&hints, false, width, theme));
    }
    RenderedFooter { lines: visible, rows }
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
            let gutter_style = Style::default().fg(theme.text_faint);
            let body_style = Style::default().fg(theme.text);
            for line in text.lines() {
                for wrapped in crate::transcript::wrap_line(line, width.saturating_sub(2).max(12)) {
                    lines.push(Line::from(vec![
                        Span::styled(CONTENT_GUTTER, gutter_style),
                        Span::styled(wrapped, body_style),
                    ]));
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
