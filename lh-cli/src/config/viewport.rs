use ratatui::{Frame, layout::Rect, text::Line, widgets::Paragraph};

use crate::{
    theme::Theme,
    ui::{
        HitMap, HitTarget, ScrollZone, ScrollbarState, ScrollbarZone,
        render_scrollbar,
    },
};

pub struct LineWindow {
    pub lines: Vec<Line<'static>>,
    pub hits: Vec<ViewportHit>,
    pub cursor: Option<ViewportCursor>,
    pub follow_line: Option<usize>,
}

pub struct ViewportHit {
    pub line: usize,
    pub start_col: usize,
    pub end_col: usize,
    pub target: HitTarget,
}

#[derive(Clone, Copy)]
pub struct ViewportCursor {
    pub line: usize,
    pub prefix_cols: usize,
    pub input_width: usize,
}

pub struct RenderedWindow {
    pub cursor_row: Option<u16>,
    pub offset: usize,
}

impl LineWindow {
    pub fn new(lines: Vec<Line<'static>>) -> Self {
        Self {
            lines,
            hits: Vec::new(),
            cursor: None,
            follow_line: None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_line_window(
    frame: &mut Frame,
    area: Rect,
    window: &LineWindow,
    scroll: Option<usize>,
    scroll_zone: ScrollZone,
    scrollbar_zone: ScrollbarZone,
    hit_map: &mut HitMap,
    dragging: bool,
    theme: &Theme,
) -> RenderedWindow {
    if area.width == 0 || area.height == 0 {
        return RenderedWindow {
            cursor_row: None,
            offset: 0,
        };
    }
    let viewport = area.height as usize;
    let total = window.lines.len();
    let max_offset = total.saturating_sub(viewport);
    let follow_offset = window.follow_line.map(|line| {
        line.saturating_sub(viewport / 2).min(max_offset)
    });
    let offset = scroll.or(follow_offset).unwrap_or(0).min(max_offset);
    let end = (offset + viewport).min(total);
    let visible = window.lines[offset..end].to_vec();
    let needs_scrollbar = total > viewport;
    let content_width = if needs_scrollbar {
        area.width.saturating_sub(1)
    } else {
        area.width
    };
    frame.render_widget(
        Paragraph::new(visible),
        Rect::new(area.x, area.y, content_width, area.height),
    );
    hit_map.push_scroll_zone(Rect::new(area.x, area.y, area.width, area.height), scroll_zone);

    for hit in &window.hits {
        if hit.line < offset || hit.line >= end {
            continue;
        }
        let row = area.y + (hit.line - offset) as u16;
        let start = hit.start_col.min(area.width as usize) as u16;
        let width = hit
            .end_col
            .saturating_sub(hit.start_col)
            .min((content_width as usize).saturating_sub(hit.start_col));
        hit_map.push_target(
            Rect::new(area.x.saturating_add(start), row, width.min(u16::MAX as usize) as u16, 1),
            hit.target.clone(),
        );
    }

    let cursor_row = window.cursor.and_then(|cursor| {
        if cursor.line < offset || cursor.line >= end {
            return None;
        }
        Some(area.y + (cursor.line - offset) as u16)
    });

    if needs_scrollbar {
        let metrics = render_scrollbar(
            frame,
            area,
            ScrollbarState {
                total_items: total,
                viewport_items: viewport,
                offset,
            },
            theme,
            dragging,
        );
        if let Some(metrics) = metrics {
            hit_map.push_scrollbar(scrollbar_zone, metrics, viewport);
        }
    }

    RenderedWindow { cursor_row, offset }
}
