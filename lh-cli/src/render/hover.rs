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
    let drawn = target.map_or_default(|target| hit_map.drawn_rows_of(target));
    for position in drawn.iter().flat_map(|row| row.positions()) {
        if let Some(cell) = buffer.cell_mut(position) {
            if theme.surface_raised != Color::Reset {
                cell.set_bg(theme.surface_raised);
            } else {
                cell.modifier.insert(Modifier::BOLD | Modifier::UNDERLINED);
            }
        }
    }
}
