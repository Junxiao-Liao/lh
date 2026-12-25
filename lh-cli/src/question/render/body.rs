use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::options::{OptionsFocus, RowSpan, render_options};
use crate::{
    question::{
        strings::{NOTE_DISPLAY, REVIEW_UNANSWERED, REVIEW_UNANSWERED_WARNING, SUBMIT_TAB},
        view::{QuestionFocus, QuestionView},
    },
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::filled_style,
};

const LEFT_ARROW: &str = "← ";
const RIGHT_ARROW: &str = "→";

pub(super) struct TabHit {
    pub(super) line: usize,
    pub(super) start_col: u16,
    pub(super) end_col: u16,
    pub(super) tab_index: usize,
}

pub(super) struct RenderedBody {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) row_spans: Vec<RowSpan>,
    pub(super) tab_hits: Vec<TabHit>,
    pub(super) selected_row: Option<usize>,
}

pub(super) fn render_scrollable_body(
    view: &QuestionView,
    ready: bool,
    width: usize,
    question_width: usize,
    theme: &Theme,
) -> RenderedBody {
    let inner = width.saturating_sub(2).max(1);
    let mut lines = Vec::new();
    let mut tab_hits = Vec::new();
    if !view.hide_submit_tab() {
        let (tab_line, hits) = render_tab_bar(view, inner, theme);
        lines.push(tab_line);
        tab_hits.extend(
            hits.into_iter()
                .map(|(start_col, end_col, tab_index)| TabHit {
                    line: 0,
                    start_col: start_col + 1,
                    end_col: end_col + 1,
                    tab_index,
                }),
        );
    }
    let mut row_spans = Vec::new();
    let mut selected_row = None;
    if view.is_in_review() {
        lines.extend(render_review_body(view, inner, theme));
    } else if let Some(entry) = view.current_entry() {
        lines.extend(
            question_lines(view, question_width)
                .into_iter()
                .skip(usize::from(view.hide_submit_tab()))
                .map(|segment| Line::styled(segment, question_style(theme))),
        );
        if entry.has_options() {
            lines.push(Line::default());
            let (option_lines, spans) = render_options(
                entry,
                OptionsFocus {
                    marked: matches!(view.focus, QuestionFocus::Options),
                    filled: ready,
                },
                lines.len(),
                inner,
                theme,
            );
            lines.extend(option_lines);
            row_spans = spans;
        }
        selected_row = Some(entry.cursor);
    }
    RenderedBody {
        lines: lines.into_iter().map(indented).collect(),
        row_spans,
        tab_hits,
        selected_row,
    }
}

pub(super) fn question_lines(view: &QuestionView, width: usize) -> Vec<String> {
    view.shown_question()
        .lines()
        .flat_map(|line| wrap_line(line, width))
        .collect()
}

pub(super) fn question_style(theme: &Theme) -> Style {
    Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD)
}

fn indented(line: Line<'static>) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    spans.extend(line.spans);
    Line { spans, ..line }
}

fn render_tab_bar(
    view: &QuestionView,
    width: usize,
    theme: &Theme,
) -> (Line<'static>, Vec<(u16, u16, usize)>) {
    let faint = Style::default().fg(theme.text_faint);
    let muted = Style::default().fg(theme.text_muted);
    let tabs = view
        .items
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let mark = if entry.is_answered() { "✓" } else { "□" };
            let style = if entry.is_answered() {
                Style::default().fg(theme.success)
            } else {
                muted
            };
            (format!(" {mark} {} ", entry.tab_label(index)), style)
        })
        .chain([(format!(" {} ", t!(SUBMIT_TAB)), muted)])
        .collect::<Vec<_>>();
    let room = width.saturating_sub(display_width(LEFT_ARROW) + display_width(RIGHT_ARROW));
    let widths = tabs
        .iter()
        .map(|(label, _)| display_width(label) + 1)
        .collect::<Vec<_>>();
    let first = (0..=view.current)
        .find(|&first| {
            widths
                .get(first..=view.current)
                .is_some_and(|shown| shown.iter().sum::<usize>() <= room)
        })
        .unwrap_or(view.current);

    let mut spans = vec![Span::styled(
        LEFT_ARROW,
        if view.current == 0 { faint } else { muted },
    )];
    let mut hits = Vec::new();
    let mut column = display_width(LEFT_ARROW);
    let last_column = column + room;
    for (index, (label, style)) in tabs.into_iter().enumerate().skip(first) {
        let label_width = display_width(&label);
        if index > view.current && column + label_width > last_column {
            break;
        }
        let style = if index == view.current {
            filled_style(theme)
        } else {
            style
        };
        spans.push(Span::styled(label, style));
        spans.push(Span::raw(" "));
        hits.push((column as u16, (column + label_width) as u16, index));
        column += label_width + 1;
    }
    spans.push(Span::styled(
        RIGHT_ARROW,
        if view.is_in_review() { faint } else { muted },
    ));
    (Line::from(spans), hits)
}

fn render_review_body(view: &QuestionView, inner: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut summary_lines = Vec::new();
    if !view.all_answered() {
        summary_lines.push(Line::from(Span::styled(
            format!("! {}", t!(REVIEW_UNANSWERED_WARNING)),
            Style::default()
                .fg(theme.warning)
                .add_modifier(Modifier::BOLD),
        )));
    }
    let unanswered_label = t!(REVIEW_UNANSWERED).to_string();
    for entry in &view.items {
        for (idx, segment) in wrap_line(&entry.item.question, inner.saturating_sub(2).max(1))
            .into_iter()
            .enumerate()
        {
            let prefix = if idx == 0 { "• " } else { "  " };
            summary_lines.push(Line::from(Span::styled(
                format!("{prefix}{segment}"),
                Style::default().fg(theme.text_strong),
            )));
        }
        let selected = entry.selected_answer_items();
        if selected.is_empty() {
            summary_lines.push(Line::from(Span::styled(
                format!("  → {unanswered_label}"),
                Style::default().fg(theme.text_faint),
            )));
        } else {
            let joined = selected.join(", ");
            for (idx, segment) in wrap_line(&joined, inner.saturating_sub(4).max(1))
                .into_iter()
                .enumerate()
            {
                let prefix = if idx == 0 { "  → " } else { "    " };
                summary_lines.push(Line::from(Span::styled(
                    format!("{prefix}{segment}"),
                    Style::default().fg(theme.success),
                )));
            }
        }
        if let Some(note) = entry.trimmed_note() {
            for segment in wrap_line(
                t!(NOTE_DISPLAY, note = note.as_str()).as_ref(),
                inner.saturating_sub(4).max(1),
            ) {
                summary_lines.push(Line::from(Span::styled(
                    format!("    {segment}"),
                    Style::default().fg(theme.accent_secondary),
                )));
            }
        }
    }
    summary_lines
}
