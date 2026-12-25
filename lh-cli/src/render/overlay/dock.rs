use ratatui::{Frame, layout::Rect};

use crate::{
    app::state::{AppState, Overlay},
    models::ModelEffortPicker,
    theme::Theme,
    ui::{HitMap, HitTarget, OverlayInputMetrics},
};

pub(crate) fn dock_height(
    overlay: Option<&Overlay>,
    width: u16,
    max_height: u16,
    theme: &Theme,
) -> u16 {
    let Some(Overlay::ModelEffort(picker)) = overlay else {
        return 0;
    };
    let content_lines =
        crate::models::model_effort_dock_content_height(picker, width.max(1) as usize, theme);
    let cap = (max_height.saturating_mul(3) / 5).max(10);
    (content_lines as u16).min(cap).max(6)
}

pub(crate) fn draw_model_dock(
    frame: &mut Frame<'_>,
    state: &AppState,
    picker: &ModelEffortPicker,
    area: Rect,
    hit_map: &mut HitMap,
) -> Option<OverlayInputMetrics> {
    if area.height < 4 || area.width < 12 {
        return None;
    }
    let (row, start_col, prefix_cols) = crate::models::render_model_effort_dock(
        frame,
        area,
        picker,
        &state.theme,
        hit_map,
        state.active_scrollbar_drag,
    )?;
    let inner_width = (area.width as usize).saturating_sub(4).max(10);
    let input = OverlayInputMetrics {
        row,
        start_col,
        inner_width,
        prefix_cols,
        masked: false,
    };
    hit_map.push_target(
        Rect::new(start_col, row, inner_width as u16, 1),
        HitTarget::InlineInput(input),
    );
    Some(input)
}
