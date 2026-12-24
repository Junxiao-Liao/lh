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

#[derive(Clone, Copy)]
pub struct LineWindowView {
    pub scroll: Option<usize>,
    pub scroll_zone: ScrollZone,
    pub scrollbar_zone: ScrollbarZone,
    pub dragging: bool,
}

#[derive(Clone, Copy)]
pub struct LineWindowMappedSpec {
    pub total_lines: usize,
    pub follow_line: Option<usize>,
    pub view: LineWindowView,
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

pub fn draw_line_window(
    frame: &mut Frame<'_>,
    area: Rect,
    window: &LineWindow,
    view: LineWindowView,
    hit_map: &mut HitMap,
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
    let (offset, end) = line_window_bounds(total, viewport, window.follow_line, view.scroll);
    let content_width = if total > viewport {
        area.width.saturating_sub(1)
    } else {
        area.width
    };
    hit_map.push_selection_region(Rect::new(area.x, area.y, content_width, area.height));
    register_box_line_regions(hit_map, &window.lines, area, offset);
    let visible = window.lines.get(offset..end).unwrap_or(&[]).to_vec();
    draw_resolved_line_window(
        frame,
        area,
        ResolvedWindowSpec {
            total,
            viewport,
            offset,
            visible,
            hits: window.hits.iter(),
            cursor: window.cursor,
            view,
        },
        hit_map,
        theme,
    )
}

pub fn draw_line_window_mapped(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: LineWindowMappedSpec,
    hit_map: &mut HitMap,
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
    let (offset, end) = line_window_bounds(
        spec.total_lines,
        viewport,
        spec.follow_line,
        spec.view.scroll,
    );
    let content_width = if spec.total_lines > viewport {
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
        ResolvedWindowSpec {
            total: spec.total_lines,
            viewport,
            offset,
            visible,
            hits: hits.iter(),
            cursor: None,
            view: spec.view,
        },
        hit_map,
        theme,
    )
}

struct ResolvedWindowSpec<I> {
    total: usize,
    viewport: usize,
    offset: usize,
    visible: Vec<Line<'static>>,
    hits: I,
    cursor: Option<ViewportCursor>,
    view: LineWindowView,
}

fn draw_resolved_line_window<'a>(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: ResolvedWindowSpec<impl Iterator<Item = &'a ViewportHit>>,
    hit_map: &mut HitMap,
    theme: &Theme,
) -> RenderedWindow {
    let end = (spec.offset + spec.viewport).min(spec.total);
    let needs_scrollbar = spec.total > spec.viewport;
    let content_width = if needs_scrollbar {
        area.width.saturating_sub(1)
    } else {
        area.width
    };
    frame.render_widget(
        Paragraph::new(spec.visible),
        Rect::new(area.x, area.y, content_width, area.height),
    );
    hit_map.push_scroll_zone(
        Rect::new(area.x, area.y, area.width, area.height),
        spec.view.scroll_zone,
    );

    for hit in spec.hits {
        if hit.line < spec.offset || hit.line >= end {
            continue;
        }
        let row = area.y + (hit.line - spec.offset) as u16;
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

    let cursor_row = spec.cursor.and_then(|cursor| {
        if cursor.line < spec.offset || cursor.line >= end {
            return None;
        }
        Some(area.y + (cursor.line - spec.offset) as u16)
    });

    if needs_scrollbar {
        let metrics = render_scrollbar(
            frame,
            area,
            ScrollbarState {
                total_items: spec.total,
                viewport_items: spec.viewport,
                offset: spec.offset,
            },
            theme,
            spec.view.dragging,
        );
        if let Some(metrics) = metrics {
            hit_map.push_scrollbar(spec.view.scrollbar_zone, metrics, spec.viewport);
        }
    }

    RenderedWindow {
        cursor_row,
        offset: spec.offset,
    }
}
