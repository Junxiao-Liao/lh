use ratatui::{Frame, layout::Rect};

use crate::{
    config::{
        model::{ConfigEdit, ConfigPane, ConfigRoute},
        pages_core::build_page_items,
        render_edit::{ModelListViewport, build_edit_window},
        render_list::{ItemsWindowSpec, build_items_window, build_rail_window},
        strings,
        surface::ConfigSurface,
    },
    theme::Theme,
    ui::{
        HitMap, OverlayInputMetrics, PanelSpec, PanelTone, ScrollZone, ScrollbarState,
        ScrollbarZone, render_scrollbar, render_split_panes, tr,
        viewport::{LineWindow, LineWindowView, RenderedWindow, draw_line_window},
    },
};

const RAIL_WIDTH: u16 = 24;

struct ModelListOverlay {
    area: Rect,
    offset: usize,
    model_list: ModelListViewport,
    dragging: bool,
}

fn dimmed_theme(theme: &Theme) -> Theme {
    let mut dimmed = theme.clone();
    dimmed.text = theme.text_muted;
    dimmed.text_strong = theme.text_muted;
    dimmed.accent = theme.text_muted;
    dimmed.title = theme.text_muted;
    dimmed.row_focus_bg = ratatui::style::Color::Reset;
    dimmed
}

pub(super) fn draw_split_content(
    frame: &mut Frame<'_>,
    area: Rect,
    surface: &ConfigSurface,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: Option<ScrollbarZone>,
) -> Option<OverlayInputMetrics> {
    let split = render_split_panes(
        frame,
        area,
        RAIL_WIDTH.min(area.width),
        surface.pane == ConfigPane::Rail,
        theme,
    );
    let rail_title = tr(strings::TITLE_CONFIG);
    let (rail_inner, _) = crate::ui::render_section_box(
        frame,
        split.left,
        &PanelSpec {
            title: Some(&rail_title),
            badge: None,
            focused: surface.pane == ConfigPane::Rail && surface.edit.is_none(),
            tone: PanelTone::Default,
            fill_bg: None,
        },
        false,
        theme,
    );
    hit_map.push_selection_region(split.left);
    hit_map.push_selection_region(rail_inner);
    hit_map.push_selection_region(split.divider);
    let body_title_text = body_title(surface, true);
    let (body_inner, _) = crate::ui::render_section_box(
        frame,
        split.right,
        &PanelSpec {
            title: Some(&body_title_text),
            badge: None,
            focused: surface.pane == ConfigPane::Body || surface.edit.is_some(),
            tone: PanelTone::Default,
            fill_bg: None,
        },
        false,
        theme,
    );
    hit_map.push_selection_region(split.right);
    hit_map.push_selection_region(body_inner);

    let rail_active = surface.pane == ConfigPane::Rail && surface.edit.is_none();
    let body_active = surface.pane == ConfigPane::Body || surface.edit.is_some();
    let dimmed = dimmed_theme(theme);
    let rail_theme = if rail_active { theme } else { &dimmed };
    let body_theme = if body_active { theme } else { &dimmed };
    let rail_width = rail_inner.width as usize;
    let rail_window = build_rail_window(surface, rail_width.saturating_sub(1).max(1), rail_theme);
    draw_line_window(
        frame,
        rail_inner,
        &rail_window,
        LineWindowView {
            scroll: surface.rail_scroll,
            scroll_zone: ScrollZone::ConfigRail,
            scrollbar_zone: ScrollbarZone::ConfigRail,
            dragging: dragging == Some(ScrollbarZone::ConfigRail),
        },
        hit_map,
        theme,
    );

    let body_width = body_inner.width as usize;
    let viewport_height = body_inner.height as usize;
    let (window, model_list) = split_body_window(surface, body_width, viewport_height, body_theme);
    let scroll = if surface.edit.is_some() {
        surface.editor_scroll
    } else {
        surface.body_scroll
    };
    let rendered = draw_line_window(
        frame,
        body_inner,
        &window,
        LineWindowView {
            scroll,
            scroll_zone: ScrollZone::ConfigBody,
            scrollbar_zone: ScrollbarZone::ConfigBody,
            dragging: dragging == Some(ScrollbarZone::ConfigBody),
        },
        hit_map,
        theme,
    );
    if let Some(model_list) = model_list {
        register_model_list_viewport(
            frame,
            &ModelListOverlay {
                area: body_inner,
                offset: rendered.offset,
                model_list,
                dragging: dragging == Some(ScrollbarZone::ConfigModelList),
            },
            hit_map,
            theme,
        );
    }
    cursor_metrics(body_inner, &window, rendered.cursor_row, surface)
}

pub(super) fn draw_narrow_content(
    frame: &mut Frame<'_>,
    area: Rect,
    surface: &ConfigSurface,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: Option<ScrollbarZone>,
) -> Option<OverlayInputMetrics> {
    let title = body_title(surface, false);
    let (inner, _) = crate::ui::render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&title),
            badge: None,
            focused: true,
            tone: PanelTone::Default,
            fill_bg: None,
        },
        false,
        theme,
    );
    hit_map.push_selection_region(inner);
    let width = inner.width as usize;
    let viewport_height = inner.height as usize;
    let (window, model_list) = if surface.edit.is_some() {
        build_edit_window(
            surface,
            width.saturating_sub(1).max(1),
            viewport_height,
            theme,
        )
    } else {
        (
            build_items_window(
                &ItemsWindowSpec {
                    items: &surface.items,
                    selectable_items: &surface.selectable_items,
                    selected_position: Some(surface.selection.selected_position()),
                    focus_rows: true,
                    width: width.saturating_sub(1).max(1),
                    inline_choice: surface.inline_choice.as_ref(),
                },
                theme,
            ),
            None,
        )
    };
    let scroll = if surface.edit.is_some() {
        surface.editor_scroll
    } else {
        surface.body_scroll
    };
    let rendered: RenderedWindow = draw_line_window(
        frame,
        inner,
        &window,
        LineWindowView {
            scroll,
            scroll_zone: ScrollZone::ConfigBody,
            scrollbar_zone: ScrollbarZone::ConfigBody,
            dragging: dragging == Some(ScrollbarZone::ConfigBody),
        },
        hit_map,
        theme,
    );
    if let Some(model_list) = model_list {
        register_model_list_viewport(
            frame,
            &ModelListOverlay {
                area: inner,
                offset: rendered.offset,
                model_list,
                dragging: dragging == Some(ScrollbarZone::ConfigModelList),
            },
            hit_map,
            theme,
        );
    }
    cursor_metrics(inner, &window, rendered.cursor_row, surface)
}

fn split_body_window(
    surface: &ConfigSurface,
    body_width: usize,
    viewport_height: usize,
    body_theme: &Theme,
) -> (LineWindow, Option<ModelListViewport>) {
    let inner_width = body_width.saturating_sub(1).max(1);
    if surface.edit.is_some() {
        build_edit_window(surface, inner_width, viewport_height, body_theme)
    } else if surface.route == ConfigRoute::Hub {
        let preview = build_page_items(surface.active_rail_page(), &surface.snapshot);
        let preview_selectable: Vec<usize> = preview
            .iter()
            .enumerate()
            .filter_map(|(index, item)| item.is_selectable().then_some(index))
            .collect();
        (
            build_items_window(
                &ItemsWindowSpec {
                    items: &preview,
                    selectable_items: &preview_selectable,
                    selected_position: None,
                    focus_rows: false,
                    width: inner_width,
                    inline_choice: None,
                },
                body_theme,
            ),
            None,
        )
    } else {
        (
            build_items_window(
                &ItemsWindowSpec {
                    items: &surface.items,
                    selectable_items: &surface.selectable_items,
                    selected_position: Some(surface.selection.selected_position()),
                    focus_rows: surface.pane == ConfigPane::Body,
                    width: inner_width,
                    inline_choice: surface.inline_choice.as_ref(),
                },
                body_theme,
            ),
            None,
        )
    }
}

fn cursor_metrics(
    area: Rect,
    window: &LineWindow,
    cursor_row: Option<u16>,
    surface: &ConfigSurface,
) -> Option<OverlayInputMetrics> {
    let cursor = window.cursor?;
    let row = cursor_row?;
    let masked = matches!(
        &surface.edit,
        Some(ConfigEdit::ExtensionDrawer(drawer)) if drawer.is_editing_masked()
    );
    Some(OverlayInputMetrics {
        row,
        start_col: area.x.saturating_add(2),
        inner_width: cursor.input_width,
        prefix_cols: cursor.prefix_cols,
        masked,
    })
}

fn register_model_list_viewport(
    frame: &mut Frame<'_>,
    overlay: &ModelListOverlay,
    hit_map: &mut HitMap,
    theme: &Theme,
) {
    let model_list = &overlay.model_list;
    if model_list.total_items <= model_list.height || model_list.height == 0 {
        return;
    }
    let list_end = model_list.start_line.saturating_add(model_list.height);
    let viewport_end = overlay.offset.saturating_add(overlay.area.height as usize);
    let visible_start = model_list.start_line.max(overlay.offset);
    let visible_end = list_end.min(viewport_end);
    if visible_end <= visible_start {
        return;
    }
    let row = overlay
        .area
        .y
        .saturating_add(visible_start.saturating_sub(overlay.offset) as u16);
    let height = (visible_end - visible_start).min(u16::MAX as usize) as u16;
    let width = model_list.width.min(overlay.area.width as usize);
    if width < 3 {
        return;
    }
    let track_x = overlay
        .area
        .x
        .saturating_add(width.saturating_sub(2) as u16);
    let track = Rect::new(track_x, row, 1, height);
    if let Some(scrollbar) = render_scrollbar(
        frame,
        track,
        ScrollbarState {
            total_items: model_list.total_items,
            viewport_items: model_list.height,
            offset: model_list.offset,
        },
        theme,
        overlay.dragging,
    ) {
        hit_map.push_scrollbar(ScrollbarZone::ConfigModelList, scrollbar, model_list.height);
    }
    hit_map.push_selection_region(Rect::new(
        overlay.area.x.saturating_add(1),
        row,
        width.saturating_sub(3).min(u16::MAX as usize) as u16,
        height,
    ));
    hit_map.push_scroll_zone(
        Rect::new(
            overlay.area.x,
            row,
            width.min(u16::MAX as usize) as u16,
            height,
        ),
        ScrollZone::ConfigModelList,
    );
}

fn body_title(surface: &ConfigSurface, is_split: bool) -> String {
    match &surface.route {
        ConfigRoute::Hub if is_split => surface.active_rail_page().title(),
        ConfigRoute::Hub => tr(strings::TITLE_CONFIG),
        ConfigRoute::Page(page) => page.title(),
    }
}
