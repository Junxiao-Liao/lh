use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::theme::Theme;

use super::{
    callout::Callout,
    hit_map::HitMap,
    panel::register_box_line_regions,
    screen::{
        ScreenRenderMetrics, clear_surface, compose_title_row, render_hairline_row,
        render_middle_with_callout,
    },
    scrollbar::{ScrollbarMetrics, ScrollbarState, render_scrollbar},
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

pub fn render_dock_frame(
    frame: &mut Frame,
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
        &dock.body,
        dock.callout.as_ref(),
        dock.scroll,
        theme,
        dock.dragging_scrollbar,
        None,
    );
    ScreenRenderMetrics {
        body_area: middle_area,
        scrollbar,
        title_row_y: area.y + 1,
        bottom_row_y: action_y,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_dock(
    frame: &mut Frame,
    area: Rect,
    title_left: Vec<Span<'static>>,
    title_right: Vec<Span<'static>>,
    body: Vec<Line<'static>>,
    callout: Option<Callout<'_>>,
    bottom_line: Line<'static>,
    scroll: usize,
    theme: &Theme,
) {
    render_dock_frame(
        frame,
        area,
        DockFrame {
            title_left,
            title_right,
            body,
            callout,
            bottom_line,
            scroll,
            dragging_scrollbar: false,
        },
        theme,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn render_dock_with_metrics(
    frame: &mut Frame,
    area: Rect,
    title_left: Vec<Span<'static>>,
    title_right: Vec<Span<'static>>,
    body: Vec<Line<'static>>,
    callout: Option<Callout<'_>>,
    bottom_line: Line<'static>,
    scroll: usize,
    theme: &Theme,
) -> ScreenRenderMetrics {
    render_dock_frame(
        frame,
        area,
        DockFrame {
            title_left,
            title_right,
            body,
            callout,
            bottom_line,
            scroll,
            dragging_scrollbar: false,
        },
        theme,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_dock_with_pinned(
    frame: &mut Frame,
    area: Rect,
    title_left: Vec<Span<'static>>,
    title_right: Vec<Span<'static>>,
    body: Vec<Line<'static>>,
    pinned_footer: Vec<Line<'static>>,
    bottom_line: Line<'static>,
    scroll: usize,
    theme: &Theme,
    dragging_scrollbar: bool,
    hit_map: &mut HitMap,
) -> PinnedDockMetrics {
    if area.width == 0 || area.height == 0 {
        return PinnedDockMetrics {
            body_area: Rect::new(area.x, area.y, 0, 0),
            pinned_area: Rect::new(area.x, area.y, 0, 0),
            scrollbar: None,
            title_row_y: area.y,
            bottom_row_y: area.y,
        };
    }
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
        return PinnedDockMetrics {
            body_area: Rect::new(area.x, middle_y, area.width, 0),
            pinned_area: Rect::new(area.x, middle_y, area.width, 0),
            scrollbar: None,
            title_row_y,
            bottom_row_y: bottom_row_y.saturating_sub(1),
        };
    }
    let pinned_height = (pinned_footer.len() as u16).min(middle_height);
    let body_height = middle_height.saturating_sub(pinned_height);
    let body_area = Rect::new(area.x, middle_y, area.width, body_height);
    let pinned_area = Rect::new(
        area.x,
        middle_y.saturating_add(body_height),
        area.width,
        pinned_height,
    );
    hit_map.push_selection_region(Rect::new(area.x, title_row_y, area.width, 1));
    hit_map.push_selection_region(body_area);
    hit_map.push_selection_region(pinned_area);
    hit_map.push_selection_region(Rect::new(
        area.x,
        bottom_row_y.saturating_sub(1),
        area.width,
        1,
    ));
    let body_width = area.width.saturating_sub(1).max(1);
    hit_map.push_selection_region(Rect::new(area.x, middle_y, body_width, body_height));
    let needs_scrollbar = body_height > 0 && body.len() > body_height as usize;
    if body_height > 0 && !body.is_empty() {
        let max_scroll = body.len().saturating_sub(body_height as usize);
        let clamped = scroll.min(max_scroll);
        let end = (clamped + body_height as usize).min(body.len());
        register_box_line_regions(
            hit_map,
            &body,
            Rect::new(area.x, middle_y, body_width, body_height),
            clamped,
        );
        frame.render_widget(
            Paragraph::new(body[clamped..end].to_vec()),
            Rect::new(area.x, middle_y, body_width, body_height),
        );
    }
    if pinned_height > 0 {
        register_box_line_regions(hit_map, &pinned_footer, pinned_area, 0);
        frame.render_widget(Paragraph::new(pinned_footer), pinned_area);
    }
    let scrollbar = if needs_scrollbar {
        render_scrollbar(
            frame,
            body_area,
            ScrollbarState {
                total_items: body.len(),
                viewport_items: body_height as usize,
                offset: scroll,
            },
            theme,
            dragging_scrollbar,
        )
    } else {
        None
    };
    PinnedDockMetrics {
        body_area,
        pinned_area,
        scrollbar,
        title_row_y,
        bottom_row_y: bottom_row_y.saturating_sub(1),
    }
}
