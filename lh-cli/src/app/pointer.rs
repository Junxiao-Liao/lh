use std::time::{Duration, Instant};

use super::{
    effect::Effect,
    event::Event,
    state::{AppState, Overlay, ToastKind},
};
use crate::{
    render::RenderMetrics,
    terminal::{MouseAction, MouseInput, ScreenSelection, extract_screen_text},
    transcript::DragSelection,
    ui::{HitTarget, ScrollZone},
};

#[derive(Default)]
pub struct PointerState {
    press_origin: Option<(u16, u16)>,
    pending_target: Option<HitTarget>,
    scrollbar_drag: Option<(ScrollZone, u16)>,
    dragged: bool,
    last_click: Option<(Instant, HitTarget)>,
    last_transcript_click: Option<(Instant, usize, usize, usize)>,
}

pub fn handle_pointer(
    state: &mut AppState,
    mouse: MouseInput,
    metrics: &RenderMetrics,
    pointer: &mut PointerState,
) -> (Vec<Event>, Option<Effect>) {
    match mouse.action {
        MouseAction::Down => pointer_down(state, mouse, metrics, pointer),
        MouseAction::Drag => pointer_drag(state, mouse, metrics, pointer),
        MouseAction::Up => pointer_up(state, mouse, metrics, pointer),
        _ => (Vec::new(), None),
    }
}

fn pointer_down(
    state: &mut AppState,
    mouse: MouseInput,
    metrics: &RenderMetrics,
    pointer: &mut PointerState,
) -> (Vec<Event>, Option<Effect>) {
    pointer.press_origin = Some((mouse.column, mouse.row));
    pointer.pending_target = None;
    pointer.dragged = false;

    if let Some((zone, scrollbar, viewport_items)) =
        metrics.hit_map.scrollbar_at(mouse.column, mouse.row)
    {
        if scrollbar.is_on_thumb(mouse.row) {
            pointer.scrollbar_drag = Some((zone, mouse.row.saturating_sub(scrollbar.thumb_top)));
            state.active_scrollbar_drag = Some(zone);
            state.drag_selection = None;
            state.screen_selection = None;
        } else {
            let current = scrollbar.offset;
            let offset = scrollbar.page_offset_for_track_click(mouse.row, current, viewport_items);
            return (
                vec![Event::ScrollbarSet {
                    zone,
                    offset,
                    max_offset: scrollbar.max_offset,
                }],
                None,
            );
        }
        return (Vec::new(), None);
    }

    match metrics.hit_map.hit_test(mouse.column, mouse.row) {
        Some(HitTarget::InlineInput(input)) => {
            if let (Some(overlay), input) = (state.active_overlay_mut(), *input)
                && mouse.row == input.row
                && mouse.column >= input.start_col
            {
                if let Overlay::Tree(tree) = overlay {
                    tree.search_active = true;
                }
                if let Some(editor) = super::overlay_input::active_overlay_editor_mut(overlay) {
                    let rel_col = (mouse.column - input.start_col) as usize;
                    let offset = crate::composer::inline_cursor_at(
                        editor,
                        input.masked,
                        input.inner_width,
                        input.prefix_cols,
                        rel_col,
                    );
                    editor.set_cursor(0, offset);
                }
            }
            state.drag_selection = None;
            state.screen_selection = None;
        }
        Some(HitTarget::Composer) => {
            state.footer.exit();
            let composer = metrics.composer_area;
            if let Some(session) = state.active_session_mut()
                && mouse.row >= composer.y
                && mouse.row < composer.y + composer.height
                && mouse.column >= composer.x
                && mouse.column < composer.x + composer.width
            {
                let rel_row = (mouse.row - composer.y) as usize;
                let rel_col = (mouse.column - composer.x) as usize;
                let (line, col) = crate::composer::composer_cursor_at(
                    &session.composer,
                    composer.width as usize,
                    metrics.composer_scroll_top,
                    rel_row,
                    rel_col,
                );
                session.composer.set_cursor(line, col);
            }
            state.drag_selection = None;
            state.screen_selection = None;
        }
        Some(target) => {
            pointer.pending_target = Some(target.clone());
            state.drag_selection = None;
            state.screen_selection = None;
        }
        None => {
            state.drag_selection = None;
            state.screen_selection = None;
        }
    }
    (Vec::new(), None)
}

fn pointer_drag(
    state: &mut AppState,
    mouse: MouseInput,
    metrics: &RenderMetrics,
    pointer: &mut PointerState,
) -> (Vec<Event>, Option<Effect>) {
    if let Some((zone, grab_offset)) = pointer.scrollbar_drag {
        if let Some((scrollbar, _)) = metrics.hit_map.scrollbar_for_zone(zone) {
            let offset = scrollbar.offset_for_row(mouse.row, grab_offset);
            return (
                vec![Event::ScrollbarSet {
                    zone,
                    offset,
                    max_offset: scrollbar.max_offset,
                }],
                None,
            );
        }
        return (Vec::new(), None);
    }

    let Some(origin) = pointer.press_origin else {
        return (Vec::new(), None);
    };
    if origin == (mouse.column, mouse.row) && !pointer.dragged {
        return (Vec::new(), None);
    }
    pointer.dragged = true;
    pointer.pending_target = None;
    if state.drag_selection.is_none() && state.screen_selection.is_none() {
        let floating_popup = point_in_floating_popup(origin.0, origin.1, metrics);
        if !floating_popup && point_in_transcript(origin.0, origin.1, metrics) {
            let (line, col) = transcript_position(origin.0, origin.1, metrics);
            state.drag_selection = Some(DragSelection::start(line, col));
        } else {
            let bounds = metrics
                .hit_map
                .selection_region_at(origin.0, origin.1)
                .unwrap_or(metrics.screen_area);
            state.screen_selection = Some(ScreenSelection::start(origin.1, origin.0, bounds));
        }
    }
    update_selection_position(state, mouse.column, mouse.row, metrics, false);
    (Vec::new(), None)
}

fn pointer_up(
    state: &mut AppState,
    mouse: MouseInput,
    metrics: &RenderMetrics,
    pointer: &mut PointerState,
) -> (Vec<Event>, Option<Effect>) {
    if pointer.scrollbar_drag.take().is_some() {
        state.active_scrollbar_drag = None;
        pointer.press_origin = None;
        pointer.dragged = false;
        pointer.pending_target = None;
        return (Vec::new(), None);
    }

    let mut copy_effect = None;
    if pointer.dragged {
        update_selection_position(state, mouse.column, mouse.row, metrics, true);
        if let Some(selection) = state.drag_selection
            && let Some(markdown) = metrics
                .line_index
                .extract_markdown(&selection)
                .map(|text| crate::transcript::trim_copied_edges(&text))
                .filter(|text| !text.is_empty())
        {
            copy_effect = Some(copy_selection_effect(state, markdown));
        } else if let Some(selection) = state.screen_selection
            && let Some(ref buffer) = metrics.frame_buffer
            && let Some(text) = extract_screen_text(buffer, &selection)
                .map(|text| crate::transcript::trim_copied_edges(&text))
                .filter(|text| !text.is_empty())
        {
            copy_effect = Some(copy_selection_effect(state, text));
        }
    } else if let Some(pending) = pointer.pending_target.take() {
        state.drag_selection = None;
        state.screen_selection = None;
        pointer.last_transcript_click = None;
        if metrics.hit_map.hit_test(mouse.column, mouse.row) == Some(&pending) {
            let now = Instant::now();
            let is_double = pointer.last_click.as_ref().is_some_and(|(when, target)| {
                target == &pending && now.duration_since(*when) <= Duration::from_millis(400)
            });
            pointer.press_origin = None;
            pointer.dragged = false;
            pointer.last_click = if is_double {
                None
            } else {
                Some((now, pending.clone()))
            };
            return (
                vec![Event::MouseClick {
                    target: pending,
                    is_double,
                }],
                None,
            );
        }
    } else if !point_in_floating_popup(mouse.column, mouse.row, metrics)
        && point_in_transcript(mouse.column, mouse.row, metrics)
    {
        let (line, column) = transcript_position(mouse.column, mouse.row, metrics);
        let now = Instant::now();
        let count = pointer
            .last_transcript_click
            .as_ref()
            .filter(|(when, last_line, last_column, _)| {
                now.duration_since(*when) <= Duration::from_millis(400)
                    && *last_line == line
                    && last_column.abs_diff(column) <= 1
            })
            .map(|(_, _, _, count)| (*count + 1).min(3))
            .unwrap_or(1);
        pointer.last_transcript_click = Some((now, line, column, count));
        if count >= 2
            && let Some(rendered) = metrics.line_index.get(line)
            && let Some((start, end)) = if count == 2 {
                crate::transcript::word_selection(rendered, column)
            } else {
                crate::transcript::line_selection(rendered)
            }
        {
            let mut selection = DragSelection::start(line, start);
            selection.finish(line, end);
            state.drag_selection = Some(selection);
            state.screen_selection = None;
            if let Some(markdown) = metrics
                .line_index
                .extract_markdown(&selection)
                .map(|text| crate::transcript::trim_copied_edges(&text))
                .filter(|text| !text.is_empty())
            {
                copy_effect = Some(copy_selection_effect(state, markdown));
            }
        }
    }

    pointer.press_origin = None;
    pointer.dragged = false;
    (Vec::new(), copy_effect)
}

fn copy_selection_effect(state: &mut AppState, text: String) -> Effect {
    let lines = text.lines().count().max(1);
    let chars = text.chars().count();
    state.set_toast(
        rust_i18n::t!("app.copied_selection", lines = lines, chars = chars).to_string(),
        ToastKind::Success,
    );
    Effect::Copy { text }
}

fn point_in_floating_popup(col: u16, row: u16, metrics: &RenderMetrics) -> bool {
    matches!(
        metrics.hit_map.scroll_zone_at(col, row),
        Some(ScrollZone::CompletionMenu)
    )
}

fn point_in_transcript(col: u16, row: u16, metrics: &RenderMetrics) -> bool {
    let area = metrics.transcript_area;
    area.height > 0
        && !metrics.line_index.is_empty()
        && row >= area.y
        && row < area.y + area.height
        && col >= area.x
        && col < area.x + area.width
}

fn transcript_position(col: u16, row: u16, metrics: &RenderMetrics) -> (usize, usize) {
    let area = metrics.transcript_area;
    let clamped_row = row.clamp(area.y, area.y + area.height.saturating_sub(1));
    let clamped_col = col.clamp(area.x, area.x + area.width.saturating_sub(1));
    let rel_row = clamped_row.saturating_sub(area.y) as usize;
    let abs_line = (metrics.start_line + rel_row).min(metrics.line_index.len().saturating_sub(1));
    (abs_line, clamped_col.saturating_sub(area.x) as usize)
}

fn update_selection_position(
    state: &mut AppState,
    col: u16,
    row: u16,
    metrics: &RenderMetrics,
    finish: bool,
) {
    if state.drag_selection.is_some() && !metrics.line_index.is_empty() {
        let (line, column) = transcript_position(col, row, metrics);
        if let Some(selection) = state.drag_selection.as_mut() {
            if finish {
                selection.finish(line, column);
            } else {
                selection.update(line, column);
            }
        }
    } else if let Some(selection) = state.screen_selection.as_mut() {
        if finish {
            selection.finish(row, col);
        } else {
            selection.update(row, col);
        }
    }
}
