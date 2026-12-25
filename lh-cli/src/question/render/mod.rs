mod body;
mod footer;
mod options;

use ratatui::{Frame, layout::Rect, style::Style, text::Span};
use rust_i18n::t;

use self::{
    body::{RenderedBody, question_lines, question_style, render_scrollable_body},
    footer::render_pinned_footer,
};
use super::{
    strings::{
        HINT_BACK, HINT_CANCEL, HINT_CHOOSE, HINT_CONFIRM, HINT_DONE, HINT_EDIT_NOTE, HINT_NOTE,
        HINT_QUESTIONS, HINT_SCROLL, HINT_SUBMIT, HINT_TOGGLE, NEXT_BUTTON, QUESTION_POSITION,
        REVIEW_TITLE, SELECT_MULTIPLE, SELECTED_COUNT,
    },
    view::{QuestionEntryState, QuestionFocus, QuestionView},
};
use crate::{
    theme::Theme,
    transcript::display_width,
    ui::{
        HitMap, HitTarget, KeyHint, OverlayInputMetrics, PinnedDockFrame, ScrollZone,
        ScrollbarZone, register_action_bar_keys, render_action_bar_with_hits,
        render_dock_with_pinned,
    },
    user_requests::{RequestFocus, focus_hints, position_label},
};

const FRAME_ROWS: usize = 4;

pub(super) const INPUT_PREFIX: &str = "› ";

pub struct QuestionDockSpec<'a> {
    pub area: Rect,
    pub view: &'a QuestionView,
    pub waiting: usize,
    pub focus: RequestFocus,
    pub theme: &'a Theme,
    pub dragging_scrollbar: bool,
}

fn action_hints(
    view: &QuestionView,
    focus: RequestFocus,
    scrollable: bool,
) -> Vec<(String, String)> {
    if focus == RequestFocus::Elsewhere {
        return focus_hints();
    }
    let mut hints = question_hints(view, scrollable);
    if focus == RequestFocus::JustOpened {
        hints.retain(|(key, _)| !key.contains("enter") && key != "n");
    }
    hints
}

fn question_hints(view: &QuestionView, scrollable: bool) -> Vec<(String, String)> {
    let mut hints = match view.current_entry() {
        None => vec![
            hint("↑↓", HINT_CHOOSE),
            hint("tab", HINT_QUESTIONS),
            hint("enter", HINT_CONFIRM),
            hint("esc", HINT_CANCEL),
        ],
        Some(entry) => match view.focus {
            QuestionFocus::Note => vec![hint("enter", HINT_DONE), hint("esc", HINT_BACK)],
            QuestionFocus::CustomAnswer => custom_answer_hints(view, entry),
            QuestionFocus::Options => options_hints(view, entry),
        },
    };
    if scrollable {
        hints.push(hint("pgup/pgdn", HINT_SCROLL));
    }
    hints
}

fn hint(key: &str, label_key: &str) -> (String, String) {
    (key.to_owned(), t!(label_key).to_ascii_lowercase())
}

fn custom_answer_hints(view: &QuestionView, entry: &QuestionEntryState) -> Vec<(String, String)> {
    let enter_label = match (entry.has_options(), view.hide_submit_tab()) {
        (true, _) if entry.item.allow_multiple => HINT_DONE,
        (_, true) => HINT_SUBMIT,
        (_, false) => NEXT_BUTTON,
    };
    let esc_label = if entry.has_options() {
        HINT_BACK
    } else {
        HINT_CANCEL
    };
    std::iter::once(hint("enter", enter_label))
        .chain(
            view.can_switch_question()
                .then(|| hint("tab", HINT_QUESTIONS)),
        )
        .chain(std::iter::once(hint("esc", esc_label)))
        .collect()
}

fn options_hints(view: &QuestionView, entry: &QuestionEntryState) -> Vec<(String, String)> {
    let choose = match entry.choice_count().min(9) {
        _ if entry.is_next_focused() => hint("enter", NEXT_BUTTON),
        _ if entry.item.allow_multiple => hint("space/enter", HINT_TOGGLE),
        0 => hint("↑↓", HINT_CHOOSE),
        count => hint(&format!("↑↓/1-{count}"), HINT_CHOOSE),
    };
    let note = if entry.trimmed_note().is_some() {
        HINT_EDIT_NOTE
    } else {
        HINT_NOTE
    };
    let confirm = (!entry.item.allow_multiple).then(|| hint("enter", HINT_CONFIRM));
    let questions = view
        .can_switch_question()
        .then(|| hint("tab", HINT_QUESTIONS));
    [choose, hint("n", note)]
        .into_iter()
        .chain(confirm)
        .chain(questions)
        .chain(std::iter::once(hint("esc", HINT_CANCEL)))
        .collect()
}

pub fn question_dock_height(
    view: &QuestionView,
    waiting: usize,
    width: usize,
    theme: &Theme,
) -> usize {
    let body_width = width.saturating_sub(1).max(1);
    let question_width = question_width(view, waiting, width, theme);
    let body = render_scrollable_body(view, true, body_width, question_width, theme);
    let pinned = render_pinned_footer(view, true, width, theme);
    body.lines.len() + pinned.lines.len() + FRAME_ROWS
}

fn question_width(view: &QuestionView, waiting: usize, width: usize, theme: &Theme) -> usize {
    let beside_question = if view.hide_submit_tab() {
        position_label(waiting, theme)
            .iter()
            .map(|span| display_width(&span.content) + 2)
            .sum()
    } else {
        0
    };
    width.saturating_sub(beside_question + 3).max(8)
}

pub fn draw_question_dock(
    frame: &mut Frame<'_>,
    spec: &QuestionDockSpec<'_>,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    let QuestionDockSpec {
        area,
        view,
        waiting,
        focus,
        theme,
        dragging_scrollbar,
    } = *spec;
    let width = area.width as usize;
    let ready = focus == RequestFocus::Ready;
    let body_width = width.saturating_sub(1).max(1);
    let question_width = question_width(view, waiting, width, theme);
    let body = render_scrollable_body(view, ready, body_width, question_width, theme);
    let mut pinned = render_pinned_footer(view, ready, width, theme);

    let middle_rows = (area.height as usize).saturating_sub(FRAME_ROWS);
    let body_rows = middle_rows.saturating_sub(pinned.lines.len());
    let scrollable = body.lines.len() > body_rows;
    let effective_scroll = compute_effective_scroll(view, &body, body_rows);

    let owned_hints = action_hints(view, focus, scrollable);
    let hints: Vec<KeyHint<'_>> = owned_hints
        .iter()
        .map(|(key, label)| KeyHint {
            key: key.as_str(),
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);

    let metrics = render_dock_with_pinned(
        frame,
        area,
        PinnedDockFrame {
            title_left: build_title_left(view, question_width, theme),
            title_right: position_label(waiting, theme),
            body: body.lines,
            pinned_footer: std::mem::take(&mut pinned.lines),
            bottom_line: action_bar.line.clone(),
            scroll: effective_scroll,
            dragging_scrollbar,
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
    pinned_input_metrics(&pinned, &metrics, width, hit_map)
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
    question_width: usize,
    theme: &Theme,
) -> Vec<Span<'static>> {
    if view.hide_submit_tab() {
        return question_lines(view, question_width)
            .into_iter()
            .take(1)
            .map(|segment| Span::styled(segment, question_style(theme)))
            .collect();
    }
    if view.is_in_review() {
        return vec![Span::styled(
            t!(REVIEW_TITLE).to_string(),
            question_style(theme),
        )];
    }
    let Some(entry) = view.current_entry() else {
        return Vec::new();
    };
    let position = (view.items.len() > 1).then(|| {
        t!(
            QUESTION_POSITION,
            current = view.current + 1,
            total = view.items.len()
        )
        .to_string()
    });
    let selection = entry.item.allow_multiple.then(|| {
        [
            t!(SELECT_MULTIPLE).to_string(),
            t!(SELECTED_COUNT, count = entry.checked_count()).to_string(),
        ]
    });
    let parts = position
        .into_iter()
        .chain(selection.into_iter().flatten())
        .collect::<Vec<_>>();
    vec![Span::styled(
        parts.join(" · "),
        Style::default().fg(theme.text_muted),
    )]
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
