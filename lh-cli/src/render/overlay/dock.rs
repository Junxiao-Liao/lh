use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{ChoiceHit, ChoiceRender, OverlayRenderResult};
use crate::{
    app::state::{AppState, Overlay},
    selection::Selection,
    theme::Theme,
    ui::{
        HitMap, HitTarget, KeyHint, ScrollZone, register_action_bar_keys,
        render_action_bar_with_hits,
    },
};

fn render_numbered_choices(
    labels: &[String],
    focused: Option<usize>,
    width: usize,
    theme: &Theme,
) -> ChoiceRender {
    let mut lines = Vec::new();
    let mut hits = Vec::new();
    let mut spans = Vec::new();
    let mut col = 0usize;
    let mut row = 0usize;
    for (index, label) in labels.iter().enumerate() {
        let text = format!("[{}] {}", index + 1, label);
        let token_width = crate::transcript::display_width(&text);
        let item_width = if focused == Some(index) {
            token_width + 2
        } else {
            token_width
        };
        let needed = item_width + if col == 0 { 0 } else { 2 };
        if col > 0 && col + needed > width {
            lines.push(Line::from(spans));
            spans = Vec::new();
            col = 0;
            row += 1;
        }
        if col > 0 {
            spans.push(Span::raw("  "));
            col += 2;
        }
        let start = col as u16;
        if focused == Some(index) {
            spans.push(Span::styled(
                format!(" {text} "),
                Style::default()
                    .bg(theme.pill_active_bg)
                    .fg(theme.pill_active_fg)
                    .add_modifier(Modifier::BOLD),
            ));
        } else {
            spans.push(Span::styled(
                format!("[{}] ", index + 1),
                Style::default().fg(theme.border),
            ));
            spans.push(Span::styled(
                label.clone(),
                Style::default().fg(theme.text_muted),
            ));
        }
        col += item_width;
        hits.push((row, start, col.min(u16::MAX as usize) as u16, index));
    }
    if !spans.is_empty() {
        lines.push(Line::from(spans));
    }
    (lines, hits)
}

fn register_scroll_metrics(
    hit_map: &mut HitMap,
    body_area: Rect,
    scrollbar: Option<crate::ui::ScrollbarMetrics>,
) {
    hit_map.push_scroll_zone(body_area, ScrollZone::OverlayPrimary);
    if let Some(scrollbar) = scrollbar {
        hit_map.push_scrollbar(
            crate::ui::ScrollbarZone::OverlayPrimary,
            scrollbar,
            body_area.height as usize,
        );
    }
}

fn register_choice_hits(
    hit_map: &mut HitMap,
    pinned_area: Rect,
    hits: Vec<ChoiceHit>,
    target: fn(usize) -> HitTarget,
) {
    for (row_offset, start, end, index) in hits {
        hit_map.push_target(
            Rect::new(
                pinned_area.x.saturating_add(start),
                pinned_area.y.saturating_add(row_offset as u16),
                end.saturating_sub(start),
                1,
            ),
            target(index),
        );
    }
}

fn trust_body(summary: &str, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let content_width = width.saturating_sub(4).max(1);
    let mut summary_lines = Vec::new();
    for raw in summary.lines() {
        for wrapped in crate::transcript::wrap_line(raw, content_width) {
            summary_lines.push(Line::styled(wrapped, Style::default().fg(theme.text_muted)));
        }
    }
    let notice = t!("app.trust_project_notice").to_string();
    let notice_lines = crate::transcript::wrap_line(&notice, content_width)
        .into_iter()
        .map(|line| Line::styled(line, Style::default().fg(theme.warning)))
        .collect();
    let mut lines = crate::ui::box_lines(
        Some(t!("trust.summary_title").as_ref()),
        None,
        summary_lines,
        width,
        false,
        crate::ui::PanelTone::Default,
        theme,
    );
    lines.push(Line::default());
    lines.extend(crate::ui::box_lines(
        Some(t!("trust.notice_title").as_ref()),
        None,
        notice_lines,
        width,
        false,
        crate::ui::PanelTone::Warning,
        theme,
    ));
    lines
}

fn trust_pinned(selection: &Selection, width: usize, theme: &Theme) -> ChoiceRender {
    let labels = selection
        .visible()
        .iter()
        .map(|entry| entry.1.to_owned())
        .collect::<Vec<_>>();
    render_numbered_choices(&labels, selection.selected_index(), width, theme)
}

pub(crate) fn dock_height(
    overlay: Option<&Overlay>,
    width: u16,
    max_height: u16,
    theme: &Theme,
) -> u16 {
    let Some(overlay) = overlay else {
        return 0;
    };
    let width = width.max(1) as usize;
    let body_width = width.saturating_sub(1).max(1);
    let cap = (max_height.saturating_mul(3) / 5).max(10);
    let content_lines = match overlay {
        Overlay::Approval { view, .. } => {
            crate::approval::render_scrollable_panels(view, body_width, theme).len()
                + crate::approval::render_pinned_choices(view, width, theme)
                    .0
                    .len()
                + 4
        }
        Overlay::Question { view, .. } => {
            crate::question::question_dock_content_height(view, width, theme)
        }
        Overlay::Trust {
            summary, selection, ..
        } => {
            trust_body(summary, body_width, theme).len()
                + trust_pinned(selection, width, theme).0.len()
                + 4
        }
        Overlay::ModelEffort(picker) => {
            crate::models::model_effort_dock_content_height(picker, width, theme)
        }
        _ => return 0,
    };
    (content_lines as u16).min(cap).max(6)
}

pub(crate) fn draw_dock(
    frame: &mut Frame<'_>,
    state: &AppState,
    overlay: &Overlay,
    area: Rect,
    hit_map: &mut HitMap,
) -> OverlayRenderResult {
    if area.height < 4 || area.width < 12 {
        return OverlayRenderResult::default();
    }
    let width = area.width as usize;
    let body_width = width.saturating_sub(1).max(1);
    let mut result = OverlayRenderResult::default();
    match overlay {
        Overlay::Approval {
            view,
            scroll,
            opened_at_ms,
            ..
        } => {
            let now = crate::engine::now_ms().0.max(0) as u64;
            let in_grace = crate::ui::is_approval_in_grace(*opened_at_ms, now);
            let mut title_left = vec![
                Span::styled(
                    t!("approval.dock_title").to_string(),
                    Style::default()
                        .fg(state.theme.warning)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" · ", Style::default().fg(state.theme.text_faint)),
                Span::styled(
                    view.action_kind.clone(),
                    Style::default()
                        .fg(state.theme.text_strong)
                        .add_modifier(Modifier::BOLD),
                ),
            ];
            if !state.pending_approvals.is_empty() {
                title_left.push(Span::styled(
                    t!(
                        "approval.pending_of",
                        count = state.pending_approvals.len() + 1
                    )
                    .to_string(),
                    Style::default().fg(state.theme.text_muted),
                ));
            }
            if in_grace {
                title_left.push(Span::styled(
                    t!("approval.review_suffix").to_string(),
                    Style::default().fg(state.theme.text_faint),
                ));
            }
            let lines = crate::approval::render_scrollable_panels(view, body_width, &state.theme);
            let (pinned, hits) = crate::approval::render_pinned_choices(view, width, &state.theme);
            let scrollable =
                lines.len() > area.height.saturating_sub(4 + pinned.len() as u16) as usize;
            let hint_pairs = crate::approval::action_hints(scrollable);
            let hints: Vec<KeyHint<'_>> = hint_pairs
                .iter()
                .map(|(key, label)| KeyHint { key, label })
                .collect();
            let action_bar = render_action_bar_with_hits(&hints, width, &state.theme);
            let bottom = action_bar.line.clone();
            let metrics = crate::ui::render_dock_with_pinned(
                frame,
                area,
                crate::ui::PinnedDockFrame {
                    title_left,
                    title_right: Vec::new(),
                    body: lines,
                    pinned_footer: pinned,
                    bottom_line: bottom,
                    scroll: *scroll,
                    dragging_scrollbar: state.active_scrollbar_drag
                        == Some(crate::ui::ScrollbarZone::OverlayPrimary),
                },
                &state.theme,
                hit_map,
            );
            register_scroll_metrics(hit_map, metrics.body_area, metrics.scrollbar);
            register_choice_hits(
                hit_map,
                metrics.pinned_area,
                hits,
                HitTarget::ApprovalChoice,
            );
            register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
        }
        Overlay::Question {
            view, opened_at_ms, ..
        } => {
            let now = crate::engine::now_ms().0.max(0) as u64;
            let in_grace = crate::ui::is_approval_in_grace(*opened_at_ms, now);
            let rendered = crate::question::draw_question_dock(
                frame,
                crate::question::QuestionDockSpec {
                    area,
                    view,
                    pending_count: state.pending_questions.len(),
                    in_grace,
                    theme: &state.theme,
                    dragging_scrollbar: state.active_scrollbar_drag,
                },
                hit_map,
            );
            result.input = rendered.input;
        }
        Overlay::Trust {
            name,
            summary,
            selection,
            scroll,
            ..
        } => {
            let title_left = vec![
                Span::styled(
                    t!("trust.title").to_string(),
                    Style::default()
                        .fg(state.theme.warning)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(" · ", Style::default().fg(state.theme.text_faint)),
                Span::styled(
                    name.clone(),
                    Style::default()
                        .fg(state.theme.text_strong)
                        .add_modifier(Modifier::BOLD),
                ),
            ];
            let lines = trust_body(summary, body_width, &state.theme);
            let (pinned, hits) = trust_pinned(selection, width, &state.theme);
            let scrollable =
                lines.len() > area.height.saturating_sub(4 + pinned.len() as u16) as usize;
            let scroll_label = t!("trust.hint_scroll").to_string();
            let choose_label = t!("trust.hint_choose").to_string();
            let quick_label = t!("trust.hint_quick").to_string();
            let confirm_label = t!("trust.hint_confirm").to_string();
            let deny_label = t!("trust.hint_deny").to_string();
            let mut hints = Vec::new();
            if scrollable {
                hints.push(KeyHint {
                    key: "pgup/pgdn",
                    label: &scroll_label,
                });
            }
            hints.extend([
                KeyHint {
                    key: "←→/↑↓",
                    label: &choose_label,
                },
                KeyHint {
                    key: "1-2",
                    label: &quick_label,
                },
                KeyHint {
                    key: "enter",
                    label: &confirm_label,
                },
                KeyHint {
                    key: "esc",
                    label: &deny_label,
                },
            ]);
            let action_bar = render_action_bar_with_hits(&hints, width, &state.theme);
            let bottom = action_bar.line.clone();
            let metrics = crate::ui::render_dock_with_pinned(
                frame,
                area,
                crate::ui::PinnedDockFrame {
                    title_left,
                    title_right: Vec::new(),
                    body: lines,
                    pinned_footer: pinned,
                    bottom_line: bottom,
                    scroll: *scroll,
                    dragging_scrollbar: state.active_scrollbar_drag
                        == Some(crate::ui::ScrollbarZone::OverlayPrimary),
                },
                &state.theme,
                hit_map,
            );
            register_scroll_metrics(hit_map, metrics.body_area, metrics.scrollbar);
            register_choice_hits(hit_map, metrics.pinned_area, hits, HitTarget::TrustChoice);
            register_action_bar_keys(area, metrics.bottom_row_y, &action_bar, &hints, hit_map);
        }
        Overlay::ModelEffort(picker) => {
            let input = crate::models::render_model_effort_dock(
                frame,
                area,
                picker,
                &state.theme,
                hit_map,
                state.active_scrollbar_drag,
            )
            .map(|(row, start_col, prefix_cols)| {
                let visual_input_width = width.saturating_sub(4).max(10);
                let input = crate::ui::OverlayInputMetrics {
                    row,
                    start_col,
                    inner_width: visual_input_width,
                    prefix_cols,
                    masked: false,
                };
                hit_map.push_target(
                    Rect::new(start_col, row, visual_input_width as u16, 1),
                    HitTarget::InlineInput(input),
                );
                input
            });
            result.input = input;
        }
        _ => {}
    }
    result
}
