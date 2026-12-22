use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    strings::{
        ANSWER_PLACEHOLDER, ANSWER_TITLE, HINT_BACK, HINT_CANCEL, HINT_CHOOSE, HINT_CONFIRM,
        HINT_DONE, HINT_EDIT_NOTE, HINT_NOTE, HINT_OPTIONS, HINT_OTHER, HINT_SCROLL, HINT_SUBMIT,
        HINT_TABS, HINT_TOGGLE, NEXT_BUTTON, NOTE_DISPLAY, NOTE_PLACEHOLDER, NOTE_PREVIEW,
        NOTE_TITLE, OPTIONS_TITLE, OTHER_FILLED, OTHER_LABEL, PANEL_TITLE, QUEUE_POSITION,
        REVIEW_CANCEL, REVIEW_SUBMIT, REVIEW_SUFFIX, REVIEW_TITLE, REVIEW_UNANSWERED,
        REVIEW_UNANSWERED_WARNING, SELECT_MULTIPLE, SELECTED_COUNT, SUBMIT_TAB, TITLE,
    },
    view::{QuestionEntryState, QuestionFocus, QuestionView},
};
use crate::{
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PanelTone, ScrollZone, ScrollbarZone,
        box_lines, register_action_bar_keys, render_action_bar_with_hits, render_dock_with_pinned,
        render_input_line,
    },
};

const INPUT_PREFIX: &str = "› ";

#[derive(Clone, Copy, Debug, Default)]
pub struct RenderedQuestionDock {
    pub input: Option<OverlayInputMetrics>,
}

struct RowSpan {
    start_line: usize,
    end_line: usize,
    index: usize,
}

struct TabHit {
    line: usize,
    start_col: u16,
    end_col: u16,
    tab_index: usize,
}

struct RenderedBody {
    lines: Vec<Line<'static>>,
    row_spans: Vec<RowSpan>,
    tab_hits: Vec<TabHit>,
    selected_row: Option<usize>,
}

struct PinnedChoiceHit {
    row: u16,
    start_col: u16,
    end_col: u16,
    index: usize,
}

struct PinnedFooter {
    lines: Vec<Line<'static>>,
    input_row_offset: Option<u16>,
    note_preview_row_offset: Option<u16>,
    choice_hits: Vec<PinnedChoiceHit>,
}

pub fn action_hints(view: &QuestionView, scrollable: bool) -> Vec<(String, String)> {
    let mut hints = Vec::new();
    if view.is_in_review() {
        hints.push(("↑↓".to_owned(), t!(HINT_CHOOSE).to_string()));
        hints.push(("←→".to_owned(), t!(HINT_TABS).to_string()));
        hints.push(("enter".to_owned(), t!(HINT_CONFIRM).to_string()));
        hints.push(("esc".to_owned(), t!(HINT_CANCEL).to_string()));
        if scrollable {
            hints.push(("pgup/pgdn".to_owned(), t!(HINT_SCROLL).to_string()));
        }
        return hints;
    }
    let Some(entry) = view.current_entry() else {
        return hints;
    };
    match view.focus {
        QuestionFocus::Note => {
            hints.push(("enter".to_owned(), t!(HINT_DONE).to_string()));
            hints.push(("esc".to_owned(), t!(HINT_BACK).to_string()));
            if scrollable {
                hints.push(("↑↓".to_owned(), t!(HINT_SCROLL).to_string()));
            }
        }
        QuestionFocus::CustomAnswer => {
            let enter_label = if entry.item.allow_multiple && entry.has_options() {
                t!(HINT_DONE).to_string()
            } else {
                t!(HINT_SUBMIT).to_string()
            };
            hints.push(("enter".to_owned(), enter_label));
            if entry.has_options() {
                hints.push(("tab".to_owned(), t!(HINT_OPTIONS).to_string()));
                hints.push(("esc".to_owned(), t!(HINT_BACK).to_string()));
            } else {
                hints.push(("esc".to_owned(), t!(HINT_CANCEL).to_string()));
            }
            if scrollable {
                hints.push(("↑↓".to_owned(), t!(HINT_SCROLL).to_string()));
            }
        }
        QuestionFocus::Options => {
            if entry.item.allow_multiple {
                if entry.is_next_focused() {
                    hints.push(("enter".to_owned(), t!(NEXT_BUTTON).to_ascii_lowercase()));
                } else {
                    hints.push(("space/enter".to_owned(), t!(HINT_TOGGLE).to_string()));
                }
            } else {
                let choose_key = if entry.choice_count() > 0 {
                    format!("↑↓/1-{}", entry.choice_count().min(9))
                } else {
                    "↑↓".to_owned()
                };
                hints.push((choose_key, t!(HINT_CHOOSE).to_string()));
            }
            let note_label = if entry.trimmed_note().is_some() {
                t!(HINT_EDIT_NOTE).to_string()
            } else {
                t!(HINT_NOTE).to_string()
            };
            hints.push(("n".to_owned(), note_label));
            if entry.item.allow_freeform && entry.has_options() {
                hints.push(("tab".to_owned(), t!(HINT_OTHER).to_string()));
            }
            if !entry.item.allow_multiple {
                hints.push(("enter".to_owned(), t!(HINT_CONFIRM).to_string()));
            } else if !view.hide_submit_tab() {
                hints.push(("←→".to_owned(), t!(HINT_TABS).to_string()));
            }
            hints.push(("esc".to_owned(), t!(HINT_CANCEL).to_string()));
            if scrollable {
                hints.push(("pgup/pgdn".to_owned(), t!(HINT_SCROLL).to_string()));
            }
        }
    }
    hints
}

pub fn question_dock_content_height(view: &QuestionView, width: usize, theme: &Theme) -> usize {
    let body_width = width.saturating_sub(1).max(1);
    let body = render_scrollable_body(view, body_width, theme);
    let pinned = render_pinned_footer(view, width, theme);
    body.lines.len() + pinned.lines.len() + 4
}

#[allow(clippy::too_many_arguments)]
pub fn draw_question_dock(
    frame: &mut Frame,
    area: Rect,
    view: &QuestionView,
    pending_count: usize,
    in_grace: bool,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging_scrollbar: Option<ScrollbarZone>,
) -> RenderedQuestionDock {
    if area.height < 4 || area.width < 12 {
        return RenderedQuestionDock::default();
    }
    let width = area.width as usize;
    let body_width = width.saturating_sub(1).max(1);
    let title_left = build_title_left(view, pending_count, in_grace, theme);

    let body = render_scrollable_body(view, body_width, theme);
    let pinned = render_pinned_footer(view, width, theme);

    let middle_height = area.height.saturating_sub(4);
    let pinned_height = (pinned.lines.len() as u16).min(middle_height);
    let body_height = middle_height.saturating_sub(pinned_height) as usize;
    let scrollable = body.lines.len() > body_height;
    let effective_scroll = compute_effective_scroll(view, &body, body_height);

    let owned_hints = action_hints(view, scrollable);
    let hints: Vec<KeyHint<'_>> = owned_hints
        .iter()
        .map(|(key, label)| KeyHint {
            key: key.as_str(),
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let bottom = action_bar.line.clone();

    let metrics = render_dock_with_pinned(
        frame,
        area,
        title_left,
        Vec::new(),
        body.lines,
        pinned.lines,
        bottom,
        effective_scroll,
        theme,
        dragging_scrollbar == Some(ScrollbarZone::OverlayPrimary),
        hit_map,
    );

    hit_map.push_scroll_zone(metrics.body_area, ScrollZone::OverlayPrimary);
    if let Some(scrollbar) = metrics.scrollbar {
        hit_map.push_scrollbar(
            ScrollbarZone::OverlayPrimary,
            scrollbar,
            metrics.body_area.height as usize,
        );
    }

    let visible_start = effective_scroll;
    let visible_end = visible_start + metrics.body_area.height as usize;
    for tab in &body.tab_hits {
        if tab.line >= visible_start && tab.line < visible_end {
            let row = metrics
                .body_area
                .y
                .saturating_add((tab.line - visible_start) as u16);
            let hit_width = tab.end_col.saturating_sub(tab.start_col);
            hit_map.push_target(
                Rect::new(
                    metrics.body_area.x.saturating_add(tab.start_col),
                    row,
                    hit_width,
                    1,
                ),
                HitTarget::QuestionTab(tab.tab_index),
            );
        }
    }

    let click_width = metrics.body_area.width.saturating_sub(1).max(1);
    for span in &body.row_spans {
        let from = span.start_line.max(visible_start);
        let to = span.end_line.min(visible_end);
        for line_index in from..to {
            let row = metrics
                .body_area
                .y
                .saturating_add((line_index - visible_start) as u16);
            hit_map.push_target(
                Rect::new(metrics.body_area.x, row, click_width, 1),
                HitTarget::QuestionOption(span.index),
            );
        }
    }

    for choice in &pinned.choice_hits {
        if metrics.pinned_area.height > choice.row {
            let hit_width = choice.end_col.saturating_sub(choice.start_col);
            hit_map.push_target(
                Rect::new(
                    metrics.pinned_area.x.saturating_add(choice.start_col),
                    metrics.pinned_area.y.saturating_add(choice.row),
                    hit_width,
                    1,
                ),
                HitTarget::QuestionOption(choice.index),
            );
        }
    }

    if let Some(preview_row_offset) = pinned.note_preview_row_offset
        && metrics.pinned_area.height > preview_row_offset
    {
        hit_map.push_target(
            Rect::new(
                metrics.pinned_area.x,
                metrics.pinned_area.y.saturating_add(preview_row_offset),
                metrics.pinned_area.width,
                1,
            ),
            HitTarget::QuestionNote,
        );
    }

    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);

    let input = pinned.input_row_offset.and_then(|input_row_offset| {
        if metrics.pinned_area.height > input_row_offset && width >= 4 {
            let input_metrics = OverlayInputMetrics {
                row: metrics.pinned_area.y.saturating_add(input_row_offset),
                start_col: metrics.pinned_area.x.saturating_add(2),
                inner_width: width.saturating_sub(4),
                prefix_cols: display_width(INPUT_PREFIX),
                masked: false,
            };
            hit_map.push_target(
                Rect::new(
                    input_metrics.start_col,
                    input_metrics.row,
                    input_metrics.inner_width.min(u16::MAX as usize) as u16,
                    1,
                ),
                HitTarget::InlineInput(input_metrics),
            );
            Some(input_metrics)
        } else {
            None
        }
    });

    RenderedQuestionDock { input }
}

fn build_title_left(
    view: &QuestionView,
    pending_count: usize,
    in_grace: bool,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let mut title_left = vec![Span::styled(
        t!(TITLE).to_string(),
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    )];
    if view.is_in_review() {
        title_left.push(Span::styled(" · ", Style::default().fg(theme.text_faint)));
        title_left.push(Span::styled(
            t!(REVIEW_TITLE).to_string(),
            Style::default().fg(theme.text_strong),
        ));
    } else if let Some(entry) = view.current_entry() {
        if view.items.len() > 1 {
            title_left.push(Span::styled(
                format!(" · {}/{}", view.current + 1, view.items.len()),
                Style::default().fg(theme.text_muted),
            ));
        }
        if entry.item.allow_multiple {
            title_left.push(Span::styled(" · ", Style::default().fg(theme.text_faint)));
            title_left.push(Span::styled(
                t!(SELECT_MULTIPLE).to_string(),
                Style::default().fg(theme.text_strong),
            ));
        }
    }
    if pending_count > 0 {
        title_left.push(Span::styled(
            t!(QUEUE_POSITION, total = (pending_count + 1).to_string()).to_string(),
            Style::default().fg(theme.text_muted),
        ));
    }
    if in_grace && !view.is_editing_text() && (view.hide_submit_tab() || view.is_in_review()) {
        title_left.push(Span::styled(
            t!(REVIEW_SUFFIX).to_string(),
            Style::default().fg(theme.text_faint),
        ));
    }
    title_left
}

fn compute_effective_scroll(
    view: &QuestionView,
    body: &RenderedBody,
    viewport_height: usize,
) -> usize {
    let max_scroll = body.lines.len().saturating_sub(viewport_height);
    let mut scroll = view.scroll.min(max_scroll);
    if view.scroll_to_selection
        && viewport_height > 0
        && let Some(selected_index) = body.selected_row
        && let Some(selected_span) = body
            .row_spans
            .iter()
            .find(|span| span.index == selected_index)
    {
        if selected_span.end_line > scroll + viewport_height {
            scroll = selected_span.end_line.saturating_sub(viewport_height);
        }
        if selected_span.start_line < scroll {
            scroll = selected_span.start_line;
        }
        scroll = scroll.min(max_scroll);
    }
    scroll
}

fn render_scrollable_body(view: &QuestionView, width: usize, theme: &Theme) -> RenderedBody {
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
        let review_lines = render_review_body(view, width, theme);
        lines.extend(review_lines);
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

fn render_question_entry(
    entry: &QuestionEntryState,
    options_focused: bool,
    base_offset: usize,
    width: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Vec<RowSpan>) {
    let inner = width.saturating_sub(4).max(1);
    let mut question_lines = Vec::new();
    for raw in entry.item.question.lines() {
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
    let mut lines = box_lines(
        Some(&panel_title),
        None,
        question_lines,
        width,
        false,
        PanelTone::Accent,
        theme,
    );

    let mut row_spans = Vec::new();
    if entry.has_options() {
        let body_options_start = base_offset + lines.len() + 1;
        let mut option_lines = Vec::new();
        for (index, option) in entry.item.options.iter().enumerate() {
            let start = body_options_start + option_lines.len();
            let focused = options_focused && entry.cursor == index;
            let checkbox = entry
                .item
                .allow_multiple
                .then(|| entry.is_option_checked(index));
            push_option_lines(
                &mut option_lines,
                index,
                &option.label,
                option.description.as_deref(),
                checkbox,
                focused,
                inner,
                theme,
            );
            let end = body_options_start + option_lines.len();
            row_spans.push(RowSpan {
                start_line: start,
                end_line: end,
                index,
            });
        }
        if let Some(other_index) = entry.other_index() {
            let start = body_options_start + option_lines.len();
            let focused = options_focused && entry.cursor == other_index;
            let checkbox = entry
                .item
                .allow_multiple
                .then(|| entry.is_option_checked(other_index));
            let other_label = match entry.trimmed_custom() {
                Some(text) => t!(OTHER_FILLED, text = text.as_str()).to_string(),
                None => t!(OTHER_LABEL).to_string(),
            };
            push_option_lines(
                &mut option_lines,
                other_index,
                &other_label,
                None,
                checkbox,
                focused,
                inner,
                theme,
            );
            let end = body_options_start + option_lines.len();
            row_spans.push(RowSpan {
                start_line: start,
                end_line: end,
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
            let end = body_options_start + option_lines.len();
            row_spans.push(RowSpan {
                start_line: start,
                end_line: end,
                index: next_index,
            });
        }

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

#[allow(clippy::too_many_arguments)]
fn push_option_lines(
    out: &mut Vec<Line<'static>>,
    index: usize,
    label: &str,
    description: Option<&str>,
    checkbox: Option<bool>,
    focused: bool,
    inner: usize,
    theme: &Theme,
) {
    let number_prefix = format!("[{}] ", index + 1);
    let checkbox_prefix = match checkbox {
        Some(true) => "[x] ",
        Some(false) => "[ ] ",
        None => "",
    };
    let marker = if focused { "▸ " } else { "  " };
    let first_prefix = format!("{marker}{checkbox_prefix}{number_prefix}");
    let prefix_width = display_width(&first_prefix);
    let label_budget = inner.saturating_sub(prefix_width).max(1);
    let indent = " ".repeat(prefix_width);
    let wrapped_label = wrap_line(label, label_budget);
    for (line_idx, segment) in wrapped_label.into_iter().enumerate() {
        if focused {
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
            if let Some(checked) = checkbox {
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
    if let Some(description) = description {
        let desc_budget = inner.saturating_sub(prefix_width).max(1);
        let desc_style = if focused {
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

fn render_pinned_footer(view: &QuestionView, width: usize, theme: &Theme) -> PinnedFooter {
    let width = width.max(4);
    let inner = width.saturating_sub(4).max(1);
    let mut lines = Vec::new();
    let mut note_preview_row_offset = None;

    if let Some(message) = &view.validation_message {
        lines.push(Line::from(Span::styled(
            format!("  {message}"),
            Style::default().fg(theme.warning),
        )));
    }

    if view.is_in_review() {
        let row = lines.len() as u16;
        let labels = [t!(REVIEW_SUBMIT).to_string(), t!(REVIEW_CANCEL).to_string()];
        let mut spans = vec![Span::raw(" ")];
        let mut col = 1usize;
        let mut choice_hits = Vec::new();
        for (index, label) in labels.iter().enumerate() {
            if index > 0 {
                spans.push(Span::raw("  "));
                col += 2;
            }
            let focused = view.review_selected == index;
            let token = format!("[{}] {}", index + 1, label);
            let start = col as u16;
            if focused {
                let text = format!(" ▸ {token} ");
                col += display_width(&text);
                spans.push(Span::styled(
                    text,
                    Style::default()
                        .fg(theme.pill_active_fg)
                        .bg(theme.pill_active_bg)
                        .add_modifier(Modifier::BOLD),
                ));
            } else {
                let prefix = format!("[{}] ", index + 1);
                col += display_width(&prefix) + display_width(label);
                spans.push(Span::styled(prefix, Style::default().fg(theme.border)));
                spans.push(Span::styled(
                    label.clone(),
                    Style::default().fg(theme.text_muted),
                ));
            }
            choice_hits.push(PinnedChoiceHit {
                row,
                start_col: start,
                end_col: col.min(u16::MAX as usize) as u16,
                index,
            });
        }
        lines.push(Line::from(spans));
        return PinnedFooter {
            lines,
            input_row_offset: None,
            note_preview_row_offset: None,
            choice_hits,
        };
    }

    let Some(entry) = view.current_entry() else {
        return PinnedFooter {
            lines,
            input_row_offset: None,
            note_preview_row_offset: None,
            choice_hits: Vec::new(),
        };
    };

    match view.focus {
        QuestionFocus::Options => {
            if let Some(note) = entry.trimmed_note() {
                note_preview_row_offset = Some(lines.len() as u16);
                let preview = t!(NOTE_PREVIEW, text = note.as_str()).to_string();
                lines.push(Line::from(Span::styled(
                    format!("  {preview}"),
                    Style::default().fg(theme.accent_secondary),
                )));
            }
            PinnedFooter {
                lines,
                input_row_offset: None,
                note_preview_row_offset,
                choice_hits: Vec::new(),
            }
        }
        QuestionFocus::CustomAnswer => {
            if let Some(note) = entry.trimmed_note() {
                note_preview_row_offset = Some(lines.len() as u16);
                let preview = t!(NOTE_PREVIEW, text = note.as_str()).to_string();
                lines.push(Line::from(Span::styled(
                    format!("  {preview}"),
                    Style::default().fg(theme.accent_secondary),
                )));
            }
            let input_row_offset = Some(lines.len() as u16 + 1);
            let placeholder = t!(ANSWER_PLACEHOLDER).to_string();
            let input_line = render_input_line(
                INPUT_PREFIX,
                Some(&placeholder),
                &entry.custom_editor,
                false,
                inner,
                theme,
            );
            let answer_title = t!(ANSWER_TITLE).to_string();
            lines.extend(box_lines(
                Some(&answer_title),
                None,
                vec![input_line],
                width,
                true,
                PanelTone::Accent,
                theme,
            ));
            PinnedFooter {
                lines,
                input_row_offset,
                note_preview_row_offset,
                choice_hits: Vec::new(),
            }
        }
        QuestionFocus::Note => {
            let input_row_offset = Some(lines.len() as u16 + 1);
            let placeholder = t!(NOTE_PLACEHOLDER).to_string();
            let input_line = render_input_line(
                INPUT_PREFIX,
                Some(&placeholder),
                &entry.note_editor,
                false,
                inner,
                theme,
            );
            let note_title = t!(NOTE_TITLE).to_string();
            lines.extend(box_lines(
                Some(&note_title),
                None,
                vec![input_line],
                width,
                true,
                PanelTone::Accent,
                theme,
            ));
            PinnedFooter {
                lines,
                input_row_offset,
                note_preview_row_offset: None,
                choice_hits: Vec::new(),
            }
        }
    }
}
