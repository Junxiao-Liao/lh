use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    question::{
        strings::{
            NEXT_BUTTON, OPTIONS_TITLE, OTHER_FILLED, OTHER_LABEL, PANEL_TITLE, SELECTED_COUNT,
        },
        view::QuestionEntryState,
    },
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{PanelTone, box_lines},
};

pub(super) struct RowSpan {
    pub(super) start_line: usize,
    pub(super) end_line: usize,
    pub(super) index: usize,
}

struct OptionLineSpec<'a> {
    index: usize,
    label: &'a str,
    description: Option<&'a str>,
    checkbox: Option<bool>,
    focused: bool,
    inner: usize,
}

pub(super) fn render_question_entry(
    entry: &QuestionEntryState,
    options_focused: bool,
    base_offset: usize,
    width: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Vec<RowSpan>) {
    let inner = width.saturating_sub(4).max(1);
    let mut lines = render_question_prompt_box(&entry.item.question, width, inner, theme);
    let mut row_spans = Vec::new();
    if entry.has_options() {
        let body_options_start = base_offset + lines.len() + 1;
        let mut option_lines = Vec::new();
        for (index, option) in entry.item.options.iter().enumerate() {
            let start = body_options_start + option_lines.len();
            push_option_lines(
                &mut option_lines,
                &OptionLineSpec {
                    index,
                    label: &option.label,
                    description: option.description.as_deref(),
                    checkbox: entry
                        .item
                        .allow_multiple
                        .then(|| entry.is_option_checked(index)),
                    focused: options_focused && entry.cursor == index,
                    inner,
                },
                theme,
            );
            row_spans.push(RowSpan {
                start_line: start,
                end_line: body_options_start + option_lines.len(),
                index,
            });
        }
        push_extra_option_rows(
            &mut option_lines,
            &mut row_spans,
            &ExtraOptionRowsSpec {
                entry,
                options_focused,
                body_options_start,
                inner,
            },
            theme,
        );
        let options_title = t!(OPTIONS_TITLE).to_string();
        let badge = entry
            .item
            .allow_multiple
            .then(|| t!(SELECTED_COUNT, count = entry.checked_count()).to_string());
        lines.extend(box_lines(
            Some(&options_title),
            badge.as_deref(),
            option_lines,
            width,
            options_focused,
            PanelTone::Default,
            theme,
        ));
    }
    (lines, row_spans)
}

fn render_question_prompt_box(
    question: &str,
    width: usize,
    inner: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut question_lines = Vec::new();
    for raw in question.lines() {
        for wrapped in wrap_line(raw, inner) {
            question_lines.push(Line::from(Span::styled(
                wrapped,
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD),
            )));
        }
    }
    if question_lines.is_empty() {
        question_lines.push(Line::default());
    }
    let panel_title = t!(PANEL_TITLE).to_string();
    box_lines(
        Some(&panel_title),
        None,
        question_lines,
        width,
        false,
        PanelTone::Accent,
        theme,
    )
}

struct ExtraOptionRowsSpec<'a> {
    entry: &'a QuestionEntryState,
    options_focused: bool,
    body_options_start: usize,
    inner: usize,
}

fn push_extra_option_rows(
    option_lines: &mut Vec<Line<'static>>,
    row_spans: &mut Vec<RowSpan>,
    spec: &ExtraOptionRowsSpec<'_>,
    theme: &Theme,
) {
    let ExtraOptionRowsSpec {
        entry,
        options_focused,
        body_options_start,
        inner,
    } = *spec;
    if let Some(other_index) = entry.other_index() {
        let start = body_options_start + option_lines.len();
        let other_label = match entry.trimmed_custom() {
            Some(text) => t!(OTHER_FILLED, text = text.as_str()).to_string(),
            None => t!(OTHER_LABEL).to_string(),
        };
        push_option_lines(
            option_lines,
            &OptionLineSpec {
                index: other_index,
                label: &other_label,
                description: None,
                checkbox: entry
                    .item
                    .allow_multiple
                    .then(|| entry.is_option_checked(other_index)),
                focused: options_focused && entry.cursor == other_index,
                inner,
            },
            theme,
        );
        row_spans.push(RowSpan {
            start_line: start,
            end_line: body_options_start + option_lines.len(),
            index: other_index,
        });
    }
    if let Some(next_index) = entry.next_button_index() {
        let start = body_options_start + option_lines.len();
        let focused = options_focused && entry.cursor == next_index;
        let label = format!("{} →", t!(NEXT_BUTTON));
        if focused {
            option_lines.push(Line::from(Span::styled(
                format!("▸ [ {label} ]"),
                Style::default()
                    .fg(theme.pill_active_fg)
                    .bg(theme.pill_active_bg)
                    .add_modifier(Modifier::BOLD),
            )));
        } else {
            option_lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(
                    format!("[ {label} ]"),
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
        }
        row_spans.push(RowSpan {
            start_line: start,
            end_line: body_options_start + option_lines.len(),
            index: next_index,
        });
    }
}

fn push_option_lines(out: &mut Vec<Line<'static>>, spec: &OptionLineSpec<'_>, theme: &Theme) {
    let number_prefix = format!("[{}] ", spec.index + 1);
    let checkbox_prefix = match spec.checkbox {
        Some(true) => "[x] ",
        Some(false) => "[ ] ",
        None => "",
    };
    let marker = if spec.focused { "▸ " } else { "  " };
    let first_prefix = format!("{marker}{checkbox_prefix}{number_prefix}");
    let prefix_width = display_width(&first_prefix);
    let label_budget = spec.inner.saturating_sub(prefix_width).max(1);
    let indent = " ".repeat(prefix_width);
    for (line_idx, segment) in wrap_line(spec.label, label_budget).into_iter().enumerate() {
        if spec.focused {
            let text = if line_idx == 0 {
                format!("{first_prefix}{segment}")
            } else {
                format!("{indent}{segment}")
            };
            out.push(Line::from(Span::styled(
                text,
                Style::default()
                    .fg(theme.pill_active_fg)
                    .bg(theme.pill_active_bg)
                    .add_modifier(Modifier::BOLD),
            )));
        } else if line_idx == 0 {
            let mut spans = vec![Span::raw(marker.to_owned())];
            if let Some(checked) = spec.checkbox {
                let check_style = if checked {
                    Style::default()
                        .fg(theme.success)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme.border)
                };
                spans.push(Span::styled(checkbox_prefix.to_owned(), check_style));
            }
            spans.push(Span::styled(
                number_prefix.clone(),
                Style::default().fg(theme.border),
            ));
            spans.push(Span::styled(
                segment,
                Style::default().fg(theme.text_strong),
            ));
            out.push(Line::from(spans));
        } else {
            out.push(Line::from(vec![
                Span::raw(indent.clone()),
                Span::styled(segment, Style::default().fg(theme.text_strong)),
            ]));
        }
    }
    if let Some(description) = spec.description {
        let desc_budget = spec.inner.saturating_sub(prefix_width).max(1);
        let desc_style = if spec.focused {
            Style::default().fg(theme.text_muted)
        } else {
            Style::default().fg(theme.text_faint)
        };
        for raw in description.lines() {
            for segment in wrap_line(raw, desc_budget) {
                out.push(Line::from(vec![
                    Span::raw(indent.clone()),
                    Span::styled(segment, desc_style),
                ]));
            }
        }
    }
}
