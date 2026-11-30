use ratatui::{Frame, layout::Rect, style::Style};

use super::glyphs::{SCROLL_THUMB, SCROLL_TRACK};
use crate::theme::Theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollbarState {
    pub total_items: usize,
    pub viewport_items: usize,
    pub offset: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollbarMetrics {
    pub track_rect: Rect,
    pub thumb_top: u16,
    pub thumb_height: u16,
    pub max_offset: usize,
    pub viewport_items: usize,
    pub offset: usize,
}

impl ScrollbarMetrics {
    pub fn contains(&self, col: u16, row: u16) -> bool {
        col >= self.track_rect.x
            && col < self.track_rect.x + self.track_rect.width
            && row >= self.track_rect.y
            && row < self.track_rect.y + self.track_rect.height
    }

    pub fn is_on_thumb(&self, row: u16) -> bool {
        row >= self.thumb_top && row < self.thumb_top + self.thumb_height
    }

    pub fn offset_for_row(&self, row: u16, grab_offset: u16) -> usize {
        let travel = self.track_rect.height.saturating_sub(self.thumb_height);
        if travel == 0 {
            return 0;
        }
        let desired = row
            .saturating_sub(self.track_rect.y)
            .saturating_sub(grab_offset)
            .min(travel);
        ((desired as u128 * self.max_offset as u128) / travel as u128) as usize
    }

    pub fn page_offset_for_track_click(
        &self,
        row: u16,
        current_offset: usize,
        viewport_items: usize,
    ) -> usize {
        let next = if row < self.thumb_top {
            current_offset.saturating_sub(viewport_items)
        } else {
            current_offset.saturating_add(viewport_items)
        };
        next.min(self.max_offset)
    }
}

pub fn clamp_scroll(scroll: usize, total: usize, viewport: usize) -> usize {
    scroll.min(total.saturating_sub(viewport))
}

pub fn render_scrollbar(
    frame: &mut Frame,
    area: Rect,
    state: ScrollbarState,
    theme: &Theme,
    dragging: bool,
) -> Option<ScrollbarMetrics> {
    if state.total_items <= state.viewport_items || area.width == 0 || area.height == 0 {
        return None;
    }
    let x = area.x + area.width - 1;
    let track_rect = Rect::new(x, area.y, 1, area.height);
    let max_offset = state.total_items.saturating_sub(state.viewport_items);
    let track_height = area.height as usize;
    let proportional =
        ((track_height as u128 * state.viewport_items as u128) / state.total_items.max(1) as u128)
            as usize;
    let thumb_height = proportional.clamp(1, track_height) as u16;
    let travel = area.height.saturating_sub(thumb_height);
    let offset = state.offset.min(max_offset);
    let thumb_offset = ((travel as u128 * offset as u128) / max_offset as u128) as u16;
    let thumb_top = area.y + thumb_offset;
    let thumb_color = if dragging {
        theme.accent
    } else {
        theme.scrollbar_thumb
    };
    for row in 0..area.height {
        frame.buffer_mut().set_string(
            x,
            area.y + row,
            SCROLL_TRACK,
            Style::default().fg(theme.scrollbar_track),
        );
    }
    for row in 0..thumb_height {
        frame.buffer_mut().set_string(
            x,
            thumb_top + row,
            SCROLL_THUMB,
            Style::default().fg(thumb_color),
        );
    }
    Some(ScrollbarMetrics {
        track_rect,
        thumb_top,
        thumb_height,
        max_offset,
        viewport_items: state.viewport_items,
        offset,
    })
}
