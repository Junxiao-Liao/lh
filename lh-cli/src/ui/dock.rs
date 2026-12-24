use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::theme::Theme;

use super::{
    Callout, ScrollbarMetrics, ScrollbarState,
    hit_map::HitMap,
    panel::register_box_line_regions,
    render_scrollbar,
    screen::{
        MiddleAreaSpec, ScreenRenderMetrics, clear_surface, compose_title_row, render_hairline_row,
        render_middle_with_callout,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinnedDockMetrics {
    pub body_area: Rect,
    pub pinned_area: Rect,
    pub scrollbar: Option<ScrollbarMetrics>,
    pub title_row_y: u16,
    pub bottom_row_y: u16,
}

pub struct DockFrame<'a> {
    pub title_left: Vec<Span<'static>>,
    pub title_right: Vec<Span<'static>>,
    pub body: Vec<Line<'static>>,
    pub callout: Option<Callout<'a>>,
    pub bottom_line: Line<'static>,
    pub scroll: usize,
    pub dragging_scrollbar: bool,
}

pub struct PinnedDockFrame {
    pub title_left: Vec<Span<'static>>,
    pub title_right: Vec<Span<'static>>,
    pub body: Vec<Line<'static>>,
    pub pinned_footer: Vec<Line<'static>>,
    pub bottom_line: Line<'static>,
    pub scroll: usize,
    pub dragging_scrollbar: bool,
}

pub fn render_dock_frame(
    frame: &mut Frame<'_>,
    area: Rect,
    dock: DockFrame<'_>,
    theme: &Theme,
) -> ScreenRenderMetrics {
    if area.width == 0 || area.height == 0 {
        return ScreenRenderMetrics {
            body_area: Rect::new(area.x, area.y, 0, 0),
            scrollbar: None,
            title_row_y: area.y,
            bottom_row_y: area.y,
        };
    }
    clear_surface(frame, area, theme);
    render_hairline_row(frame, Rect::new(area.x, area.y, area.width, 1), theme);

    let bottom_row_y = area.y + area.height - 1;
    if area.height == 1 {
        return ScreenRenderMetrics {
            body_area: Rect::new(area.x, area.y + 1, area.width, 0),
            scrollbar: None,
            title_row_y: area.y,
            bottom_row_y,
        };
    }
    let title_line = compose_title_row(dock.title_left, dock.title_right, area.width as usize);
    frame.render_widget(
        Paragraph::new(title_line),
        Rect::new(area.x, area.y + 1, area.width, 1),
    );

    if area.height == 2 {
        return ScreenRenderMetrics {
            body_area: Rect::new(area.x, area.y + 2, area.width, 0),
            scrollbar: None,
            title_row_y: area.y + 1,
            bottom_row_y,
        };
    }
    if area.height == 3 {
        render_hairline_row(frame, Rect::new(area.x, area.y + 2, area.width, 1), theme);
        return ScreenRenderMetrics {
            body_area: Rect::new(area.x, area.y + 2, area.width, 0),
            scrollbar: None,
            title_row_y: area.y + 1,
            bottom_row_y,
        };
    }

    let bottom_rule_y = area.y + area.height - 1;
    let action_y = bottom_rule_y - 1;
    frame.render_widget(
        Paragraph::new(dock.bottom_line),
        Rect::new(area.x, action_y, area.width, 1),
    );
    render_hairline_row(
        frame,
        Rect::new(area.x, bottom_rule_y, area.width, 1),
        theme,
    );

    let middle_area = Rect::new(area.x, area.y + 2, area.width, area.height - 4);
    let scrollbar = render_middle_with_callout(
        frame,
        middle_area,
        MiddleAreaSpec {
            body: &dock.body,
            callout: dock.callout.as_ref(),
            scroll: dock.scroll,
            dragging_scrollbar: dock.dragging_scrollbar,
        },
        theme,
        None,
    );
    ScreenRenderMetrics {
        body_area: middle_area,
        scrollbar,
        title_row_y: area.y + 1,
        bottom_row_y: action_y,
    }
}

pub fn render_dock_with_pinned(
    frame: &mut Frame<'_>,
    area: Rect,
    dock: PinnedDockFrame,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> PinnedDockMetrics {
    if area.width == 0 || area.height == 0 {
        return empty_pinned_metrics(area.x, area.y, area.width, area.y, area.y);
    }
    let PinnedDockFrame {
        title_left,
        title_right,
        body,
        pinned_footer,
        bottom_line,
        scroll,
        dragging_scrollbar,
    } = dock;
    clear_surface(frame, area, theme);
    render_hairline_row(frame, Rect::new(area.x, area.y, area.width, 1), theme);
    let title_row_y = area.y + 1;
    let bottom_row_y = area.y + area.height - 1;
    if area.height >= 2 {
        let title_line = compose_title_row(title_left, title_right, area.width as usize);
        frame.render_widget(
            Paragraph::new(title_line),
            Rect::new(area.x, title_row_y, area.width, 1),
        );
        render_hairline_row(frame, Rect::new(area.x, bottom_row_y, area.width, 1), theme);
    }
    if area.height >= 3 {
        frame.render_widget(
            Paragraph::new(bottom_line),
            Rect::new(area.x, bottom_row_y.saturating_sub(1), area.width, 1),
        );
    }
    let middle_y = area.y + 2;
    let middle_height = area.height.saturating_sub(4);
    if middle_height == 0 {
        return empty_pinned_metrics(
            area.x,
            middle_y,
            area.width,
            title_row_y,
            bottom_row_y.saturating_sub(1),
        );
    }
    draw_pinned_middle(
        frame,
        area,
        PinnedMiddleSpec {
            middle_y,
            middle_height,
            title_row_y,
            bottom_row_y: bottom_row_y.saturating_sub(1),
            body,
            pinned_footer,
            scroll,
            dragging_scrollbar,
        },
        theme,
        hit_map,
    )
}

fn empty_pinned_metrics(
    x: u16,
    y: u16,
    width: u16,
    title_row_y: u16,
    bottom_row_y: u16,
) -> PinnedDockMetrics {
    PinnedDockMetrics {
        body_area: Rect::new(x, y, width, 0),
        pinned_area: Rect::new(x, y, width, 0),
        scrollbar: None,
        title_row_y,
        bottom_row_y,
    }
}

struct PinnedMiddleSpec {
    middle_y: u16,
    middle_height: u16,
    title_row_y: u16,
    bottom_row_y: u16,
    body: Vec<Line<'static>>,
    pinned_footer: Vec<Line<'static>>,
    scroll: usize,
    dragging_scrollbar: bool,
}

fn draw_pinned_middle(
    frame: &mut Frame<'_>,
    area: Rect,
    spec: PinnedMiddleSpec,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> PinnedDockMetrics {
    let pinned_height = (spec.pinned_footer.len() as u16).min(spec.middle_height);
    let body_height = spec.middle_height.saturating_sub(pinned_height);
    let body_area = Rect::new(area.x, spec.middle_y, area.width, body_height);
    let pinned_area = Rect::new(
        area.x,
        spec.middle_y.saturating_add(body_height),
        area.width,
        pinned_height,
    );
    hit_map.push_selection_region(Rect::new(area.x, spec.title_row_y, area.width, 1));
    hit_map.push_selection_region(body_area);
    hit_map.push_selection_region(pinned_area);
    hit_map.push_selection_region(Rect::new(area.x, spec.bottom_row_y, area.width, 1));
    let body_width = area.width.saturating_sub(1).max(1);
    hit_map.push_selection_region(Rect::new(area.x, spec.middle_y, body_width, body_height));
    let needs_scrollbar = body_height > 0 && spec.body.len() > body_height as usize;
    if body_height > 0 && !spec.body.is_empty() {
        let max_scroll = spec.body.len().saturating_sub(body_height as usize);
        let clamped = spec.scroll.min(max_scroll);
        let end = (clamped + body_height as usize).min(spec.body.len());
        let rect = Rect::new(area.x, spec.middle_y, body_width, body_height);
        register_box_line_regions(hit_map, &spec.body, rect, clamped);
        if let Some(slice) = spec.body.get(clamped..end) {
            frame.render_widget(Paragraph::new(slice.to_vec()), rect);
        }
    }
    if pinned_height > 0 {
        register_box_line_regions(hit_map, &spec.pinned_footer, pinned_area, 0);
        frame.render_widget(Paragraph::new(spec.pinned_footer), pinned_area);
    }
    let scrollbar = if needs_scrollbar {
        render_scrollbar(
            frame,
            body_area,
            ScrollbarState {
                total_items: spec.body.len(),
                viewport_items: body_height as usize,
                offset: spec.scroll,
            },
            theme,
            spec.dragging_scrollbar,
        )
    } else {
        None
    };
    PinnedDockMetrics {
        body_area,
        pinned_area,
        scrollbar,
        title_row_y: spec.title_row_y,
        bottom_row_y: spec.bottom_row_y,
    }
}
