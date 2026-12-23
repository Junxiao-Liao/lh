use ratatui::{Frame, layout::Rect, text::Line};

use crate::{
    models::{render_effort_panel, render_model_list_panel},
    onboarding::{
        catalog::{OnboardingStatus, row_lines_for_step},
        step_render::render_step_content,
        steps::{OnboardingFlow, OnboardingStep, SetupFocus},
        strings,
    },
    theme::Theme,
    ui::{
        HitMap, HitTarget, KvRow, ScrollZone, ScrollbarMetrics, ScrollbarState, ScrollbarZone,
        render_kv_row, render_scrollbar,
    },
};

pub(super) struct ModelScrollSpec {
    pub(super) total_items: usize,
    pub(super) list_height: usize,
    pub(super) list_offset: usize,
    pub(super) list_start_line: usize,
    pub(super) model_list_height: usize,
}

pub(super) struct StepBodyView {
    pub(super) lines: Vec<Line<'static>>,
    pub(super) rel_cursor: Option<(usize, usize)>,
    pub(super) input_x_offset: u16,
    pub(super) model_rows: Vec<(usize, usize)>,
    pub(super) effort_hits: Vec<(usize, usize, usize, usize)>,
    pub(super) model_scroll: Option<ModelScrollSpec>,
}

pub(super) struct StepScrollbarSpec {
    pub(super) content_area: Rect,
    pub(super) scrollbar_area: Option<Rect>,
    pub(super) model_page: bool,
    pub(super) model_scroll: Option<ModelScrollSpec>,
    pub(super) total: usize,
    pub(super) viewport: usize,
    pub(super) effective_scroll: usize,
    pub(super) dragging_scrollbar: Option<ScrollbarZone>,
}

pub(super) struct StepHitsSpec<'a, 'b> {
    pub(super) content_area: Rect,
    pub(super) flow: &'a OnboardingFlow,
    pub(super) status: &'a OnboardingStatus<'b>,
    pub(super) effective_scroll: usize,
    pub(super) model_rows: Vec<(usize, usize)>,
    pub(super) effort_hits: Vec<(usize, usize, usize, usize)>,
}

pub(super) fn build_step_body(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    content_area: Rect,
    theme: &Theme,
) -> StepBodyView {
    let content_width = content_area.width as usize;
    let viewport = content_area.height as usize;
    let content_focused = flow.focus == SetupFocus::Content;
    let mut model_rows = Vec::new();
    let mut effort_hits = Vec::new();
    let mut model_scroll = None;
    let (lines, rel_cursor, input_x_offset) = if flow.current == OnboardingStep::Model {
        if let Some(picker) = &flow.model_picker {
            if picker.in_effort_stage() {
                let (lines, hits, effort_cursor) =
                    render_effort_panel(picker, content_width, content_focused, theme);
                effort_hits = hits
                    .into_iter()
                    .map(|(start, end, index)| (start, end, index, 1usize))
                    .collect();
                (lines, effort_cursor, 2u16)
            } else {
                let mut list_budget = viewport.saturating_sub(4).max(1);
                if picker.selection.len() > list_budget {
                    list_budget = viewport.saturating_sub(5).max(1);
                }
                let list = render_model_list_panel(
                    picker,
                    content_width,
                    list_budget,
                    content_focused,
                    theme,
                );
                model_scroll = Some(ModelScrollSpec {
                    total_items: list.total_items,
                    list_height: list.list_height,
                    list_offset: list.list_offset,
                    list_start_line: list.list_start_line,
                    model_list_height: viewport,
                });
                model_rows = list
                    .row_hits
                    .iter()
                    .copied()
                    .filter(|(line_index, _)| *line_index < viewport)
                    .collect();
                let cursor = list
                    .cursor
                    .and_then(|(line, col)| (line < viewport).then_some((line, col)));
                (list.lines, cursor, 2u16)
            }
        } else {
            let current = if status.active_model.is_empty()
                || status.active_model == rust_i18n::t!("app.no_model").as_ref()
            {
                rust_i18n::t!(strings::UNSET).to_string()
            } else {
                status.active_model.to_owned()
            };
            (
                vec![render_kv_row(
                    &KvRow {
                        label: rust_i18n::t!(strings::PRIMARY_MODEL).as_ref(),
                        value: &current,
                        meta: rust_i18n::t!(strings::LOADING_CATALOG).as_ref(),
                        inherited: false,
                        focused: content_focused,
                        muted_value: status.active_model.is_empty()
                            || status.active_model == rust_i18n::t!("app.no_model").as_ref(),
                        warning: false,
                        prefix: None,
                    },
                    18,
                    content_width,
                    theme,
                )],
                None,
                0u16,
            )
        }
    } else {
        let (lines, cursor) = render_step_content(flow, status, content_width, theme);
        (lines, cursor, 0u16)
    };
    StepBodyView {
        lines,
        rel_cursor,
        input_x_offset,
        model_rows,
        effort_hits,
        model_scroll,
    }
}

pub(super) fn draw_step_scrollbar(
    frame: &mut Frame<'_>,
    spec: StepScrollbarSpec,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Option<ScrollbarMetrics> {
    if spec.model_page {
        if let Some(scroll) = spec.model_scroll {
            let visible_rows = scroll.list_height.min(
                scroll
                    .model_list_height
                    .saturating_sub(scroll.list_start_line),
            );
            if scroll.total_items > visible_rows && visible_rows > 0 {
                let row_y = spec
                    .content_area
                    .y
                    .saturating_add(scroll.list_start_line as u16);
                hit_map.push_scroll_zone(
                    Rect::new(
                        spec.content_area.x,
                        row_y,
                        spec.content_area.width,
                        visible_rows as u16,
                    ),
                    ScrollZone::OverlayList,
                );
                let track_x = spec
                    .content_area
                    .x
                    .saturating_add(spec.content_area.width.saturating_sub(2));
                let track = Rect::new(track_x, row_y, 1, visible_rows as u16);
                if let Some(scrollbar) = render_scrollbar(
                    frame,
                    track,
                    ScrollbarState {
                        total_items: scroll.total_items,
                        viewport_items: visible_rows,
                        offset: scroll.list_offset,
                    },
                    theme,
                    spec.dragging_scrollbar == Some(ScrollbarZone::OverlayList),
                ) {
                    hit_map.push_scrollbar(ScrollbarZone::OverlayList, scrollbar, visible_rows);
                }
            }
        }
        return None;
    }
    if let Some(scrollbar_rect) = spec.scrollbar_area
        && let Some(scrollbar) = render_scrollbar(
            frame,
            scrollbar_rect,
            ScrollbarState {
                total_items: spec.total,
                viewport_items: spec.viewport,
                offset: spec.effective_scroll,
            },
            theme,
            spec.dragging_scrollbar == Some(ScrollbarZone::OverlayPrimary),
        )
    {
        hit_map.push_scroll_zone(
            spec.content_area.union(scrollbar.track_rect),
            ScrollZone::OverlayPrimary,
        );
        return Some(scrollbar);
    }
    None
}

pub(super) fn register_step_hits(hit_map: &mut HitMap, spec: StepHitsSpec<'_, '_>) {
    for (line_index, row_index) in row_lines_for_step(
        spec.flow.current,
        spec.status.available_providers.len(),
        spec.status.extensions,
    ) {
        register_scrolled_row_hit(
            hit_map,
            spec.content_area,
            line_index,
            spec.effective_scroll,
            HitTarget::OnboardingRow(row_index),
        );
    }
    for (line_index, position) in spec.model_rows {
        register_scrolled_row_hit(
            hit_map,
            spec.content_area,
            line_index,
            spec.effective_scroll,
            HitTarget::ModelRow(position),
        );
    }
    for (start, end, index, line_index) in spec.effort_hits {
        if line_index >= spec.effective_scroll {
            let row = spec.content_area.y + (line_index - spec.effective_scroll) as u16;
            if row < spec.content_area.y + spec.content_area.height {
                hit_map.push_target(
                    Rect::new(
                        spec.content_area.x + 2 + start.min(u16::MAX as usize) as u16,
                        row,
                        end.saturating_sub(start).min(u16::MAX as usize) as u16,
                        1,
                    ),
                    HitTarget::ModelEffortOption(index),
                );
            }
        }
    }
}

fn register_scrolled_row_hit(
    hit_map: &mut HitMap,
    content_area: Rect,
    line_index: usize,
    scroll: usize,
    target: HitTarget,
) {
    if line_index < scroll {
        return;
    }
    let visible = line_index - scroll;
    if visible >= content_area.height as usize {
        return;
    }
    hit_map.push_target(
        Rect::new(
            content_area.x,
            content_area.y + visible as u16,
            content_area.width,
            1,
        ),
        target,
    );
}
