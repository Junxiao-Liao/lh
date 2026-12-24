mod body;
mod footer;
mod options;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::Span,
};
use rust_i18n::t;

use self::{
    body::{RenderedBody, render_scrollable_body},
    footer::render_pinned_footer,
};
use super::{
    strings::{
        HINT_BACK, HINT_CANCEL, HINT_CHOOSE, HINT_CONFIRM, HINT_DONE, HINT_EDIT_NOTE, HINT_NOTE,
        HINT_SCROLL, HINT_SUBMIT, HINT_TABS, HINT_TOGGLE, NEXT_BUTTON, QUEUE_POSITION,
        REVIEW_SUFFIX, REVIEW_TITLE, SELECT_MULTIPLE, TITLE,
    },
    view::{QuestionFocus, QuestionView},
};
use crate::{
    theme::Theme,
    transcript::display_width,
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PinnedDockFrame, ScrollZone,
        ScrollbarZone, register_action_bar_keys, render_action_bar_with_hits,
        render_dock_with_pinned,
    },
};

pub(super) const INPUT_PREFIX: &str = "› ";

#[derive(Clone, Copy, Debug, Default)]
pub struct RenderedQuestionDock {
    pub input: Option<OverlayInputMetrics>,
}

pub struct QuestionDockSpec<'a> {
    pub area: Rect,
    pub view: &'a QuestionView,
    pub pending_count: usize,
    pub in_grace: bool,
    pub theme: &'a Theme,
    pub dragging_scrollbar: Option<ScrollbarZone>,
}

pub fn action_hints(view: &QuestionView, scrollable: bool) -> Vec<(String, String)> {
    let mut hints = Vec::new();
    if view.is_in_review() {
        hints.push(("↑↓".to_owned(), t!(HINT_CHOOSE).to_string()));
        hints.push(("tab".to_owned(), t!(HINT_TABS).to_string()));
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
        }
        QuestionFocus::CustomAnswer => {
            let enter_label = if entry.item.allow_multiple && entry.has_options() {
                t!(HINT_DONE).to_string()
            } else {
                t!(HINT_SUBMIT).to_string()
            };
            hints.push(("enter".to_owned(), enter_label));
            let esc_key = if entry.has_options() {
                HINT_BACK
            } else {
                HINT_CANCEL
            };
            hints.push(("esc".to_owned(), t!(esc_key).to_string()));
        }
        QuestionFocus::Options => options_action_hints(view, entry, &mut hints),
    }
    if scrollable {
        hints.push(("pgup/pgdn".to_owned(), t!(HINT_SCROLL).to_string()));
    }
    hints
}

fn options_action_hints(
    view: &QuestionView,
    entry: &crate::question::view::QuestionEntryState,
    hints: &mut Vec<(String, String)>,
) {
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
    let note_key = if entry.trimmed_note().is_some() {
        HINT_EDIT_NOTE
    } else {
        HINT_NOTE
    };
    hints.push(("n".to_owned(), t!(note_key).to_string()));
    if !entry.item.allow_multiple {
        hints.push(("enter".to_owned(), t!(HINT_CONFIRM).to_string()));
    }
    if !view.hide_submit_tab() {
        hints.push(("tab".to_owned(), t!(HINT_TABS).to_string()));
    }
    hints.push(("esc".to_owned(), t!(HINT_CANCEL).to_string()));
}

pub fn question_dock_content_height(view: &QuestionView, width: usize, theme: &Theme) -> usize {
    let body_width = width.saturating_sub(1).max(1);
    let body = render_scrollable_body(view, body_width, theme);
    let pinned = render_pinned_footer(view, width, theme);
    body.lines.len() + pinned.lines.len() + 4
}

pub fn draw_question_dock(
    frame: &mut Frame<'_>,
    spec: &QuestionDockSpec<'_>,
    hit_map: &mut HitMap,
) -> RenderedQuestionDock {
    let QuestionDockSpec {
        area,
        view,
        pending_count,
        in_grace,
        theme,
        dragging_scrollbar,
    } = *spec;
    if area.height < 4 || area.width < 12 {
        return RenderedQuestionDock::default();
    }
    let width = area.width as usize;
    let body_width = width.saturating_sub(1).max(1);
    let title_left = build_title_left(view, pending_count, in_grace, theme);
    let body = render_scrollable_body(view, body_width, theme);
    let mut pinned = render_pinned_footer(view, width, theme);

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
        PinnedDockFrame {
            title_left,
            title_right: Vec::new(),
            body: body.lines,
            pinned_footer: std::mem::take(&mut pinned.lines),
            bottom_line: bottom,
            scroll: effective_scroll,
            dragging_scrollbar: dragging_scrollbar == Some(ScrollbarZone::OverlayPrimary),
        },
        theme,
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
    register_body_hits(
        hit_map,
        &body.tab_hits,
        &body.row_spans,
        &metrics,
        effective_scroll,
    );
    register_pinned_hits(&pinned, &metrics, hit_map);
    register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
    let input = pinned_input_metrics(&pinned, &metrics, width, hit_map);
    RenderedQuestionDock { input }
}

fn register_pinned_hits(
    pinned: &footer::PinnedFooter,
    metrics: &crate::ui::PinnedDockMetrics,
    hit_map: &mut HitMap,
) {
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
}

fn pinned_input_metrics(
    pinned: &footer::PinnedFooter,
    metrics: &crate::ui::PinnedDockMetrics,
    width: usize,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    pinned.input_row_offset.and_then(|input_row_offset| {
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
    })
}

fn register_body_hits(
    hit_map: &mut HitMap,
    tab_hits: &[body::TabHit],
    row_spans: &[options::RowSpan],
    metrics: &crate::ui::PinnedDockMetrics,
    effective_scroll: usize,
) {
    let visible_start = effective_scroll;
    let visible_end = visible_start + metrics.body_area.height as usize;
    for tab in tab_hits {
        if tab.line >= visible_start && tab.line < visible_end {
            let row = metrics
                .body_area
                .y
                .saturating_add((tab.line - visible_start) as u16);
            hit_map.push_target(
                Rect::new(
                    metrics.body_area.x.saturating_add(tab.start_col),
                    row,
                    tab.end_col.saturating_sub(tab.start_col),
                    1,
                ),
                HitTarget::QuestionTab(tab.tab_index),
            );
        }
    }
    let click_width = metrics.body_area.width.saturating_sub(1).max(1);
    for span in row_spans {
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
