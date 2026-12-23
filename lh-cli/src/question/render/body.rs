use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::options::{RowSpan, render_question_entry};
use crate::{
    question::{
        strings::{
            NOTE_DISPLAY, REVIEW_TITLE, REVIEW_UNANSWERED, REVIEW_UNANSWERED_WARNING, SUBMIT_TAB,
        },
        view::{QuestionFocus, QuestionView},
    },
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{PanelTone, box_lines},
};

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
    width: usize,
    theme: &Theme,
) -> RenderedBody {
    let width = width.max(4);
    let mut lines = Vec::new();
    let mut tab_hits = Vec::new();
    if !view.hide_submit_tab() {
        let (tab_line, hits) = render_tab_bar(view, width, theme);
        let line_index = lines.len();
        lines.push(tab_line);
        for (start_col, end_col, tab_index) in hits {
            tab_hits.push(TabHit {
                line: line_index,
                start_col,
                end_col,
                tab_index,
            });
        }
    }
    if view.is_in_review() {
        lines.extend(render_review_body(view, width, theme));
        return RenderedBody {
            lines,
            row_spans: Vec::new(),
            tab_hits,
            selected_row: None,
        };
    }
    let Some(entry) = view.current_entry() else {
        return RenderedBody {
            lines,
            row_spans: Vec::new(),
            tab_hits,
            selected_row: None,
        };
    };
    let (question_lines, row_spans) = render_question_entry(
        entry,
        matches!(view.focus, QuestionFocus::Options),
        lines.len(),
        width,
        theme,
    );
    lines.extend(question_lines);
    RenderedBody {
        lines,
        row_spans,
        tab_hits,
        selected_row: Some(entry.cursor),
    }
}

fn render_tab_bar(
    view: &QuestionView,
    width: usize,
    theme: &Theme,
) -> (Line<'static>, Vec<(u16, u16, usize)>) {
    let mut spans = Vec::new();
    let mut hits = Vec::new();
    let mut col = 0usize;

    let left_arrow = " ← ";
    let left_style = if view.current == 0 {
        Style::default().fg(theme.text_faint)
    } else {
        Style::default().fg(theme.text_muted)
    };
    spans.push(Span::styled(left_arrow, left_style));
    col += display_width(left_arrow);

    for (index, entry) in view.items.iter().enumerate() {
        let active = view.current == index;
        let mark = if entry.is_answered() { "✓" } else { "□" };
        let label = format!(" {mark} {} ", entry.tab_label(index));
        let token_width = display_width(&label);
        if col + token_width + 4 > width {
            break;
        }
        let start = col as u16;
        let style = if active {
            Style::default()
                .fg(theme.pill_active_fg)
                .bg(theme.pill_active_bg)
                .add_modifier(Modifier::BOLD)
        } else if entry.is_answered() {
            Style::default().fg(theme.success)
        } else {
            Style::default().fg(theme.text_muted)
        };
        spans.push(Span::styled(label, style));
        col += token_width;
        hits.push((start, col.min(u16::MAX as usize) as u16, index));
        spans.push(Span::raw(" "));
        col += 1;
    }

    let submit_active = view.is_in_review();
    let submit_label = format!(" ✓ {} ", t!(SUBMIT_TAB));
    let submit_width = display_width(&submit_label);
    if col + submit_width + 3 <= width {
        let start = col as u16;
        let style = if submit_active {
            Style::default()
                .fg(theme.pill_active_fg)
                .bg(theme.pill_active_bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_muted)
        };
        spans.push(Span::styled(submit_label, style));
        col += submit_width;
        hits.push((start, col.min(u16::MAX as usize) as u16, view.items.len()));
    }

    let right_style = if view.is_in_review() {
        Style::default().fg(theme.text_faint)
    } else {
        Style::default().fg(theme.text_muted)
    };
    spans.push(Span::styled(" →", right_style));
    (Line::from(spans), hits)
}

fn render_review_body(view: &QuestionView, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let inner = width.saturating_sub(4).max(1);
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
    let review_title = t!(REVIEW_TITLE).to_string();
    box_lines(
        Some(&review_title),
        None,
        summary_lines,
        width,
        false,
        PanelTone::Accent,
        theme,
    )
}
