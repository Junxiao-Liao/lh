use ratatui::{
    buffer::Buffer,
    style::{Color, Modifier},
};

use crate::{
    theme::Theme,
    ui::{HitMap, HitTarget},
};

pub fn apply_hover_highlight(
    buffer: &mut Buffer,
    hit_map: &HitMap,
    target: Option<&HitTarget>,
    theme: &Theme,
) {
    let Some(target) = target else {
        return;
    };
    let Some(rect) = hit_map.rect_for_target(target) else {
        return;
    };
    let area = buffer.area;
    let max_row = area.y.saturating_add(area.height).saturating_sub(1);
    let max_col = area.x.saturating_add(area.width).saturating_sub(1);
    let row_from = rect.y.clamp(area.y, max_row);
    let row_to = rect
        .y
        .saturating_add(rect.height)
        .saturating_sub(1)
        .clamp(area.y, max_row);
    let col_from = rect.x.clamp(area.x, max_col);
    let col_to = rect
        .x
        .saturating_add(rect.width)
        .saturating_sub(1)
        .clamp(area.x, max_col);
    for row in row_from..=row_to {
        for col in col_from..=col_to {
            if let Some(cell) = buffer.cell_mut((col, row)) {
                if theme.row_focus_bg != Color::Reset {
                    cell.set_bg(theme.row_focus_bg);
                } else {
                    cell.modifier.insert(Modifier::REVERSED);
                }
                cell.modifier.insert(Modifier::UNDERLINED);
            }
        }
    }
}
