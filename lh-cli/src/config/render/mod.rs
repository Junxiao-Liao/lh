mod hints;
mod model_body;
mod rows;

use std::borrow::Cow;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

use self::{
    hints::key_hints,
    model_body::{draw_model_list_scrollbar, model_effort_window},
    rows::{EditedValue, RowColumns, RowsView, cut_meaning, rows_window},
};
use super::{
    drawer_items::{drawer_edited_placeholder, drawer_items, drawer_selected_row},
    model::{ConfigEdit, ConfigItem, ConfigPageId, ConfigPane, ConfigRoute},
    pages_core::build_page_items,
    strings,
    surface::{ConfigSurface, has_two_panes},
};
use crate::{
    theme::{RowFocus, Theme},
    ui::{
        HitMap, HitTarget, OverlayInputMetrics, PanelSpec, PanelTone, ScrollZone, ScrollbarZone,
        StatusBannerTone, draw_empty_screen_with_scope, draw_muted_lines, fill_focused_row, glyphs,
        render_hairline, render_section_box, render_status_banner, split_top, tr,
        viewport::{LineWindow, LineWindowView, ViewportHit, draw_line_window},
        wrap_line,
    },
};

const RAIL_WIDTH: u16 = 22;
const SMALLEST_ROWS_HEIGHT: u16 = 4;

struct ShownRows<'a> {
    items: Cow<'a, [ConfigItem]>,
    selected: Option<usize>,
    edited: Option<EditedValue<'a>>,
}

pub fn draw_config_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    surface: &ConfigSurface,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: Option<ScrollbarZone>,
) -> Option<OverlayInputMetrics> {
    let is_split = has_two_panes(area.width);
    let screen = draw_empty_screen_with_scope(
        frame,
        area,
        (&[&tr(strings::BREADCRUMB_CONFIG)], surface.target_scope),
        &key_hints(surface, is_split),
        theme,
        hit_map,
    );
    let body_area = if is_split {
        let content = screen.body_area;
        let rail_width = RAIL_WIDTH.min(content.width);
        let rail_area = Rect::new(content.x, content.y, rail_width, content.height);
        draw_rail(frame, rail_area, surface, theme, hit_map, dragging);
        Rect::new(
            content.x + rail_width,
            content.y,
            content.width - rail_width,
            content.height,
        )
    } else {
        screen.body_area
    };
    let is_focused = !rail_has_focus(surface, is_split);
    let faded = faded_theme(theme);
    let theme = if is_focused { theme } else { &faded };
    let title = body_title(surface, is_split);
    let inner = draw_frame(frame, body_area, &title, is_focused, theme, hit_map);
    if let Some(ConfigEdit::ModelEffort(picker)) = &surface.edit {
        let (window, list) = model_effort_window(
            picker,
            surface.model_list_scroll,
            inner.width.saturating_sub(1).max(1) as usize,
            inner.height as usize,
            theme,
        );
        let view = body_view(surface.editor_scroll, dragging);
        let rendered = draw_line_window(frame, inner, &window, view, hit_map, theme);
        if let Some(list) = list {
            let dragging = dragging == Some(ScrollbarZone::ConfigModelList);
            draw_model_list_scrollbar(
                frame,
                inner,
                (&list, rendered.offset, dragging),
                hit_map,
                theme,
            );
        }
        return input_metrics(inner, &window, rendered.cursor_row, false);
    }
    let shown = shown_rows(surface, is_split);
    draw_rows(frame, inner, (surface, shown), theme, hit_map, dragging)
}

fn rail_has_focus(surface: &ConfigSurface, is_split: bool) -> bool {
    is_split && surface.pane == ConfigPane::Rail && surface.edit.is_none()
}

fn faded_theme(theme: &Theme) -> Theme {
    let mut faded = theme.clone();
    faded.text = theme.text_muted;
    faded.text_strong = theme.text_muted;
    faded.accent = theme.text_muted;
    faded.title = theme.text_muted;
    faded.row_focus = RowFocus::Hidden;
    faded
}

fn draw_frame(
    frame: &mut Frame<'_>,
    area: Rect,
    title: &str,
    focused: bool,
    theme: &Theme,
    hit_map: &mut HitMap,
) -> Rect {
    let (inner, _) = render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(title),
            badge: None,
            focused,
            tone: PanelTone::Default,
            fill_bg: None,
        },
        false,
        theme,
    );
    hit_map.push_selection_region(area);
    hit_map.push_selection_region(inner);
    inner
}

fn body_title(surface: &ConfigSurface, is_split: bool) -> String {
    if surface.route == ConfigRoute::Hub && !is_split {
        return String::new();
    }
    let open_layers = match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => vec![picker.slot.label()],
        Some(ConfigEdit::ExtensionDrawer(drawer)) => std::iter::once(drawer.extension_name.clone())
            .chain(drawer.open_server_name())
            .collect(),
        _ => Vec::new(),
    };
    std::iter::once(surface.active_rail_page().title())
        .chain(open_layers)
        .collect::<Vec<_>>()
        .join(glyphs::CRUMB_SEP)
}

fn draw_rail(
    frame: &mut Frame<'_>,
    area: Rect,
    surface: &ConfigSurface,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: Option<ScrollbarZone>,
) {
    let is_focused = rail_has_focus(surface, true);
    let inner = draw_frame(frame, area, "", is_focused, theme, hit_map);
    let width = inner.width as usize;
    let mut window = LineWindow::new(
        ConfigPageId::ALL
            .iter()
            .enumerate()
            .map(|(index, page)| {
                rail_line(
                    page.title(),
                    index == surface.rail_index,
                    is_focused,
                    width,
                    theme,
                )
            })
            .collect(),
    );
    window.follow_line = Some(surface.rail_index);
    if surface.edit.is_none() {
        window.hits = (0..ConfigPageId::ALL.len())
            .map(|index| ViewportHit {
                line: index,
                start_col: 0,
                end_col: width,
                target: HitTarget::ConfigRailPage(index),
            })
            .collect();
    }
    let view = LineWindowView {
        scroll: surface.rail_scroll,
        scroll_zone: ScrollZone::ConfigRail,
        scrollbar_zone: ScrollbarZone::ConfigRail,
        dragging: dragging == Some(ScrollbarZone::ConfigRail),
    };
    draw_line_window(frame, inner, &window, view, hit_map, theme);
}

fn rail_line(
    title: String,
    is_current: bool,
    is_focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    if !is_current {
        let style = Style::default().fg(theme.text_muted);
        return Line::from(vec![
            Span::raw(glyphs::EMPTY_GUTTER),
            Span::styled(title, style),
        ]);
    }
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let gutter = if is_focused {
        Span::styled(glyphs::FOCUS_GUTTER, bold.fg(theme.accent))
    } else {
        Span::styled(glyphs::WAITING_GUTTER, bold.fg(theme.text_muted))
    };
    let spans = vec![gutter, Span::styled(title, bold.fg(theme.text_strong))];
    Line::from(if is_focused {
        fill_focused_row(spans, width, theme)
    } else {
        spans
    })
}

fn shown_rows(surface: &ConfigSurface, is_split: bool) -> ShownRows<'_> {
    if let Some(ConfigEdit::ExtensionDrawer(drawer)) = &surface.edit {
        return ShownRows {
            items: Cow::Owned(drawer_items(drawer)),
            selected: Some(drawer_selected_row(drawer)),
            edited: drawer.editor.as_ref().map(|editor| EditedValue {
                editor,
                masked: drawer.is_editing_masked(),
                placeholder: drawer_edited_placeholder(drawer),
            }),
        };
    }
    if is_split && surface.route == ConfigRoute::Hub {
        return ShownRows {
            items: Cow::Owned(build_page_items(
                surface.active_rail_page(),
                &surface.snapshot,
            )),
            selected: None,
            edited: None,
        };
    }
    let edited = match &surface.edit {
        Some(ConfigEdit::Value { editor, .. }) => Some((editor, None)),
        Some(ConfigEdit::NewModelProtocol { editor }) => {
            Some((editor, Some(tr(strings::PLACEHOLDER_MODEL))))
        }
        _ => None,
    };
    ShownRows {
        items: Cow::Borrowed(&surface.items),
        selected: (!rail_has_focus(surface, is_split))
            .then(|| surface.selection.selected_position()),
        edited: edited.map(|(editor, placeholder)| EditedValue {
            editor,
            masked: false,
            placeholder,
        }),
    }
}

fn draw_rows(
    frame: &mut Frame<'_>,
    inner: Rect,
    (surface, shown): (&ConfigSurface, ShownRows<'_>),
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: Option<ScrollbarZone>,
) -> Option<OverlayInputMetrics> {
    let width = inner.width.saturating_sub(1).max(1) as usize;
    let columns = RowColumns::of(&shown.items, width);
    let banner = message_lines(surface, width, theme);
    let tallest_note = shown
        .items
        .iter()
        .map(|item| columns.note_lines(item).len())
        .chain([banner.len()])
        .max()
        .unwrap_or(0) as u16;
    let reserved = if tallest_note == 0 {
        0
    } else {
        (tallest_note + 1).min(inner.height.saturating_sub(SMALLEST_ROWS_HEIGHT))
    };
    let (rows_area, below) = split_top(inner, inner.height - reserved);
    let (rule_area, note_area) = split_top(below, 1);
    let selected_item = shown.selected.and_then(|selected| {
        shown
            .items
            .iter()
            .filter(|item| item.is_selectable())
            .nth(selected)
    });
    let masked = shown.edited.as_ref().is_some_and(|edited| edited.masked);
    let view = RowsView {
        items: &shown.items,
        selected: shown.selected,
        edited: shown.edited,
        choice: surface.inline_choice.as_ref(),
    };
    let window = rows_window(&view, &columns, theme);
    let scroll = if surface.edit.is_some() {
        surface.editor_scroll
    } else {
        surface.body_scroll
    };
    let line_view = body_view(scroll, dragging);
    let rendered = draw_line_window(frame, rows_area, &window, line_view, hit_map, theme);
    let note = match &surface.inline_choice {
        Some(choice) => wrap_line(&cut_meaning(choice, width), width.saturating_sub(2).max(1)),
        None => selected_item.map_or_default(|item| columns.note_lines(item)),
    };
    if !banner.is_empty() || note.iter().any(|line| !line.is_empty()) {
        render_hairline(frame, rule_area, theme);
    }
    if banner.is_empty() {
        draw_muted_lines(frame, note_area, note, theme);
    } else {
        frame.render_widget(ratatui::widgets::Paragraph::new(banner), note_area);
    }
    hit_map.push_selection_region(note_area);
    input_metrics(rows_area, &window, rendered.cursor_row, masked)
}

fn message_lines(surface: &ConfigSurface, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    if matches!(surface.edit, Some(ConfigEdit::ConfirmRevoke(_))) {
        let question = tr(strings::REVOKE_QUESTION);
        return render_status_banner(&question, StatusBannerTone::Warning, width, theme);
    }
    let tone = if surface.message_is_error {
        StatusBannerTone::Warning
    } else {
        StatusBannerTone::Info
    };
    surface
        .message
        .as_deref()
        .map_or_default(|message| render_status_banner(message, tone, width, theme))
}

fn body_view(scroll: Option<usize>, dragging: Option<ScrollbarZone>) -> LineWindowView {
    LineWindowView {
        scroll,
        scroll_zone: ScrollZone::ConfigBody,
        scrollbar_zone: ScrollbarZone::ConfigBody,
        dragging: dragging == Some(ScrollbarZone::ConfigBody),
    }
}

fn input_metrics(
    area: Rect,
    window: &LineWindow,
    cursor_row: Option<u16>,
    masked: bool,
) -> Option<OverlayInputMetrics> {
    let cursor = window.cursor?;
    Some(OverlayInputMetrics {
        row: cursor_row?,
        start_col: area.x,
        inner_width: cursor.input_width,
        prefix_cols: cursor.prefix_cols,
        masked,
    })
}
