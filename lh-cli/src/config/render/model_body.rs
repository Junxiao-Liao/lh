use ratatui::{Frame, layout::Rect};

use crate::{
    models::{ModelEffortPicker, render_effort_choice, render_model_list},
    theme::Theme,
    ui::{
        HitMap, HitTarget, ScrollZone, ScrollbarState, ScrollbarZone, render_scrollbar,
        viewport::{LineWindow, ViewportCursor, ViewportHit},
    },
};

#[derive(Clone, Copy)]
pub(super) struct ModelListViewport {
    pub start_line: usize,
    pub height: usize,
    pub total_items: usize,
    pub offset: usize,
    pub width: usize,
}

pub(super) fn model_effort_window(
    picker: &ModelEffortPicker,
    model_list_scroll: Option<usize>,
    width: usize,
    viewport_height: usize,
    theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    if picker.in_effort_stage() {
        let effort = render_effort_choice(picker, width, theme);
        let line = effort.effort_line;
        let hits = effort
            .option_hits
            .iter()
            .map(|(start_col, end_col, index)| ViewportHit {
                line,
                start_col: *start_col,
                end_col: *end_col,
                target: HitTarget::ModelEffortOption(*index),
            })
            .collect();
        return (
            LineWindow {
                lines: effort.lines,
                hits,
                cursor: effort.cursor_column.map(|prefix_cols| ViewportCursor {
                    line,
                    prefix_cols,
                    input_width: width,
                }),
                follow_line: Some(line),
            },
            None,
        );
    }
    let list = render_model_list(picker, width, viewport_height, model_list_scroll, theme);
    let selected = picker.selection.selected_position();
    let window = LineWindow {
        hits: list
            .row_hits
            .iter()
            .map(|(line, position)| ViewportHit {
                line: *line,
                start_col: 0,
                end_col: width,
                target: HitTarget::ModelRow(*position),
            })
            .collect(),
        cursor: Some(ViewportCursor {
            line: 0,
            prefix_cols: list.cursor_column,
            input_width: width,
        }),
        follow_line: list
            .row_hits
            .iter()
            .find(|(_, position)| *position == selected)
            .map(|(line, _)| *line),
        lines: list.lines,
    };
    let viewport = ModelListViewport {
        start_line: list.list_start_line,
        height: list.list_height,
        total_items: list.total_items,
        offset: list.list_offset,
        width,
    };
    (window, Some(viewport))
}

pub(super) fn draw_model_list_scrollbar(
    frame: &mut Frame<'_>,
    area: Rect,
    (list, scrolled, dragging): (&ModelListViewport, usize, bool),
    hit_map: &mut HitMap,
    theme: &Theme,
) {
    if list.total_items <= list.height {
        return;
    }
    let first = list.start_line.max(scrolled);
    let last = (list.start_line + list.height).min(scrolled + area.height as usize);
    let width = list.width.min(area.width as usize) as u16;
    if last <= first || width < 3 {
        return;
    }
    let list_area = Rect::new(
        area.x,
        area.y + (first - scrolled) as u16,
        width,
        (last - first) as u16,
    );
    let track = Rect::new(list_area.right() - 1, list_area.y, 1, list_area.height);
    let state = ScrollbarState {
        total_items: list.total_items,
        viewport_items: list.height,
        offset: list.offset,
    };
    if let Some(scrollbar) = render_scrollbar(frame, track, state, theme, dragging) {
        hit_map.push_scrollbar(ScrollbarZone::ConfigModelList, scrollbar, list.height);
    }
    hit_map.push_scroll_zone(list_area, ScrollZone::ConfigModelList);
}
