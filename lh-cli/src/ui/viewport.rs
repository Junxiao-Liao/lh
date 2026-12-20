use ratatui::{Frame, layout::Rect, text::Line, widgets::Paragraph};

use crate::{
    theme::Theme,
    ui::{
        HitMap, HitTarget, ScrollZone, ScrollbarState, ScrollbarZone, register_box_line_regions,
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

pub fn line_window_bounds(
    total_lines: usize,
    viewport_lines: usize,
    follow_line: Option<usize>,
    scroll: Option<usize>,
) -> (usize, usize) {
    let max_offset = total_lines.saturating_sub(viewport_lines);
    let follow_offset =
        follow_line.map(|line| line.saturating_sub(viewport_lines / 2).min(max_offset));
    let offset = scroll.or(follow_offset).unwrap_or(0).min(max_offset);
    let end = (offset + viewport_lines).min(total_lines);
    (offset, end)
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
    let (offset, end) = line_window_bounds(total, viewport, window.follow_line, scroll);
    let content_width = if total > viewport {
        area.width.saturating_sub(1)
    } else {
        area.width
    };
    hit_map.push_selection_region(Rect::new(area.x, area.y, content_width, area.height));
    register_box_line_regions(hit_map, &window.lines, area, offset);
    let visible = window.lines[offset..end].to_vec();
    let hits = window.hits.iter();
    draw_resolved_line_window(
        frame,
        area,
        total,
        viewport,
        offset,
        visible,
        hits,
        window.cursor,
        scroll_zone,
        scrollbar_zone,
        hit_map,
        dragging,
        theme,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn draw_line_window_mapped(
    frame: &mut Frame,
    area: Rect,
    total_lines: usize,
    follow_line: Option<usize>,
    scroll: Option<usize>,
    scroll_zone: ScrollZone,
    scrollbar_zone: ScrollbarZone,
    hit_map: &mut HitMap,
    dragging: bool,
    theme: &Theme,
    mut render_line: impl FnMut(usize) -> Option<(Line<'static>, Vec<ViewportHit>)>,
) -> RenderedWindow {
    if area.width == 0 || area.height == 0 {
        return RenderedWindow {
            cursor_row: None,
            offset: 0,
        };
    }
    let viewport = area.height as usize;
    let (offset, end) = line_window_bounds(total_lines, viewport, follow_line, scroll);
    let content_width = if total_lines > viewport {
        area.width.saturating_sub(1)
    } else {
        area.width
    };
    hit_map.push_selection_region(Rect::new(area.x, area.y, content_width, area.height));
    let mut visible = Vec::new();
    let mut hits = Vec::new();
    for line_index in offset..end {
        if let Some((line, mut line_hits)) = render_line(line_index) {
            visible.push(line);
            hits.append(&mut line_hits);
        }
    }
    draw_resolved_line_window(
        frame,
        area,
        total_lines,
        viewport,
        offset,
        visible,
        hits.iter(),
        None,
        scroll_zone,
        scrollbar_zone,
        hit_map,
        dragging,
        theme,
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_resolved_line_window<'a>(
    frame: &mut Frame,
    area: Rect,
    total: usize,
    viewport: usize,
    offset: usize,
    visible: Vec<Line<'static>>,
    hits: impl Iterator<Item = &'a ViewportHit>,
    cursor: Option<ViewportCursor>,
    scroll_zone: ScrollZone,
    scrollbar_zone: ScrollbarZone,
    hit_map: &mut HitMap,
    dragging: bool,
    theme: &Theme,
) -> RenderedWindow {
    let end = (offset + viewport).min(total);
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
    hit_map.push_scroll_zone(
        Rect::new(area.x, area.y, area.width, area.height),
        scroll_zone,
    );

    for hit in hits {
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
            Rect::new(
                area.x.saturating_add(start),
                row,
                width.min(u16::MAX as usize) as u16,
                1,
            ),
            hit.target.clone(),
        );
    }

    let cursor_row = cursor.and_then(|cursor| {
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
