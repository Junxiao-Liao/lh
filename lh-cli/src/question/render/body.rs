use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::options::{OptionsFocus, RowSpan, render_options};
use crate::{
    question::{
        strings::{NOTE_DISPLAY, REVIEW_UNANSWERED, SUBMIT_TAB},
        view::{QuestionFocus, QuestionView},
    },
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::filled_style,
};

const MORE_ON_THE_LEFT: &str = "← ";
const MORE_ON_THE_RIGHT: &str = "→";

pub(super) struct TabBar {
    pub(super) spans: Vec<Span<'static>>,
    pub(super) hits: Vec<TabHit>,
}

pub(super) struct TabHit {
    pub(super) start_col: u16,
    pub(super) end_col: u16,
    pub(super) tab_index: usize,
}

pub(super) struct RenderedBody {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) row_spans: Vec<RowSpan>,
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
                !view.hide_submit_tab(),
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
        .fg(theme.title)
        .add_modifier(Modifier::BOLD)
}

fn indented(line: Line<'static>) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    spans.extend(line.spans);
    Line { spans, ..line }
}

pub(super) fn render_tab_bar(view: &QuestionView, width: usize, theme: &Theme) -> TabBar {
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
    let arrows = display_width(MORE_ON_THE_LEFT) + display_width(MORE_ON_THE_RIGHT);
    let room = width.saturating_sub(arrows);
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

    let tab_count = tabs.len();
    let mut spans = Vec::new();
    let mut hits: Vec<TabHit> = Vec::new();
    let mut column = 0;
    if first > 0 {
        spans.push(Span::styled(MORE_ON_THE_LEFT, muted));
        column += display_width(MORE_ON_THE_LEFT);
    }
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
        hits.push(TabHit {
            start_col: column as u16,
            end_col: (column + label_width) as u16,
            tab_index: index,
        });
        column += label_width + 1;
    }
    if hits
        .last()
        .is_some_and(|last| last.tab_index + 1 < tab_count)
    {
        spans.push(Span::styled(MORE_ON_THE_RIGHT, muted));
    }
    TabBar { spans, hits }
}

fn render_review_body(view: &QuestionView, inner: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut summary_lines = Vec::new();
    let unanswered_label = t!(REVIEW_UNANSWERED).to_string();
    for entry in &view.items {
        for (idx, segment) in wrap_line(&entry.item.question, inner.saturating_sub(2).max(1))
            .into_iter()
            .enumerate()
        {
            let prefix = if idx == 0 { "• " } else { "  " };
            summary_lines.push(Line::from(Span::styled(
                format!("{prefix}{segment}"),
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD),
            )));
        }
        let selected = entry.selected_answer_items();
        if selected.is_empty() {
            summary_lines.push(Line::from(Span::styled(
                format!("  → {unanswered_label}"),
                Style::default().fg(theme.warning),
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
