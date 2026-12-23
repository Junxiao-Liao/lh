use ratatui::{
    buffer::Buffer,
    style::{Color, Modifier},
};

use crate::{
    theme::Theme,
    ui::{HitMap, HitTarget},
};

pub(super) fn apply_hover_highlight(
    buffer: &mut Buffer,
    hit_map: &HitMap,
    target: Option<&HitTarget>,
    theme: &Theme,
) {
    let Some(target) = target else {
        return;
    };
    if matches!(target, HitTarget::Composer) {
        return;
    }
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
        let mut first_col = None;
        let mut last_col = None;
        for col in col_from..=col_to {
            let visible = buffer
                .cell((col, row))
                .is_some_and(|cell| !cell.symbol().trim().is_empty());
            if visible {
                first_col.get_or_insert(col);
                last_col = Some(col);
            }
        }
        let (Some(first_col), Some(last_col)) = (first_col, last_col) else {
            continue;
        };
        for col in first_col..=last_col {
            if let Some(cell) = buffer.cell_mut((col, row)) {
                if theme.surface_raised != Color::Reset {
                    cell.set_bg(theme.surface_raised);
                } else if theme.row_focus_bg != Color::Reset {
                    cell.set_bg(theme.row_focus_bg);
                } else {
                    cell.modifier.insert(Modifier::BOLD);
                    if theme.border_focus != Color::Reset {
                        cell.set_fg(theme.border_focus);
                    }
                }
            }
        }
    }
}
