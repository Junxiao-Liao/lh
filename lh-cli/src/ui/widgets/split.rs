use ratatui::{Frame, layout::Rect, style::Style};

use crate::theme::Theme;
use crate::ui::glyphs::BOX_VERTICAL;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitResult {
    pub left: Rect,
    pub divider: Rect,
    pub right: Rect,
}

pub fn render_split_panes(
    frame: &mut Frame<'_>,
    area: Rect,
    left_width: u16,
    divider_focused: bool,
    theme: &Theme,
) -> SplitResult {
    let left_width = left_width.min(area.width);
    let divider_width = u16::from(left_width < area.width);
    let left = Rect::new(area.x, area.y, left_width, area.height);
    let divider = Rect::new(area.x + left_width, area.y, divider_width, area.height);
    let right_x = divider.x + divider_width;
    let right_width = area.width.saturating_sub(left_width + divider_width);
    let right = Rect::new(right_x, area.y, right_width, area.height);
    if divider_width > 0 {
        let color = if divider_focused {
            theme.border_focus
        } else {
            theme.border
        };
        for row in 0..divider.height {
            frame.buffer_mut().set_string(
                divider.x,
                divider.y + row,
                BOX_VERTICAL,
                Style::default().fg(color),
            );
        }
    }
    SplitResult {
        left,
        divider,
        right,
    }
}
