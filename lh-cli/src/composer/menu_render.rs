use ratatui::{Frame, layout::Rect, widgets::Clear};

use crate::{
    app::state::AppState,
    commands::{self, ArgShape},
    theme::Theme,
    ui::{
        HitMap, HitTarget, KeyHint, PanelSpec, PanelTone, PickColumns, PickRow, PickRows,
        ScrollZone, ScrollbarZone, draw_muted_lines, draw_pick_rows, render_action_bar,
        render_section_box, split_top, tr, truncate_start, viewport::LineWindowView,
    },
};

use super::{Menu, MenuItem, MenuKind, strings};

const MOST_ROWS: usize = 8;
const MOST_ABOUT_LINES: usize = 3;
const FRAME_AND_FOOTER_HEIGHT: usize = 3;
const SMALLEST_WIDTH: u16 = 8;

pub fn draw_menu(
    frame: &mut Frame<'_>,
    menu: &Menu,
    composer_area: Rect,
    state: &AppState,
    hit_map: &mut HitMap,
) {
    let theme = &state.theme;
    let items = menu.visible_items();
    let room = (composer_area.y as usize).saturating_sub(FRAME_AND_FOOTER_HEIGHT);
    if items.is_empty() || room == 0 || composer_area.width < SMALLEST_WIDTH {
        return;
    }
    let inner_width = composer_area.width as usize - 2;
    let rows = menu_rows(menu.kind, &items, inner_width);
    let columns = PickColumns::of(&rows, inner_width);
    let list_height = rows.len().min(MOST_ROWS).min(room);
    let about_height = rows
        .iter()
        .map(|row| columns.about_lines(row).len())
        .max()
        .unwrap_or(0)
        .min(MOST_ABOUT_LINES)
        .min(room - list_height);
    let height = (list_height + about_height + FRAME_AND_FOOTER_HEIGHT) as u16;
    let area = Rect::new(
        composer_area.x,
        composer_area.y - height,
        composer_area.width,
        height,
    );
    let inner = draw_menu_frame(frame, menu.kind, area, theme);
    hit_map.push_selection_region(area);
    hit_map.push_scroll_zone(area, ScrollZone::CompletionMenu);
    let (list_area, below) = split_top(inner, list_height as u16);
    let selected = menu.selection.selected_position();
    draw_pick_rows(
        frame,
        list_area,
        &PickRows {
            rows: &rows,
            columns: &columns,
            selected: Some(selected),
            view: LineWindowView {
                scroll: menu.scroll_offset,
                scroll_zone: ScrollZone::CompletionMenu,
                scrollbar_zone: ScrollbarZone::CompletionMenu,
                dragging: state.active_scrollbar_drag == Some(ScrollbarZone::CompletionMenu),
            },
        },
        theme,
        hit_map,
    );
    let (about_area, footer_area) = split_top(below, about_height as u16);
    if let Some(row) = rows.get(selected) {
        draw_muted_lines(frame, about_area, columns.about_lines(row), theme);
        hit_map.push_selection_region(about_area);
    }
    let hints = key_hints(menu.kind, items.get(selected).copied());
    let hints: Vec<KeyHint<'_>> = hints
        .iter()
        .map(|(key, label)| KeyHint { key, label })
        .collect();
    let footer = render_action_bar(&hints, footer_area.width as usize, theme);
    frame.render_widget(footer, footer_area);
    hit_map.push_selection_region(footer_area);
}

fn draw_menu_frame(frame: &mut Frame<'_>, kind: MenuKind, area: Rect, theme: &Theme) -> Rect {
    let title = tr(match kind {
        MenuKind::Commands => strings::COMMANDS_TITLE,
        MenuKind::Files => strings::FILES_TITLE,
    });
    frame.render_widget(Clear, area);
    render_section_box(
        frame,
        area,
        &PanelSpec {
            title: Some(&title),
            badge: None,
            focused: true,
            tone: PanelTone::Default,
            fill_bg: Some(theme.surface_raised),
        },
        false,
        theme,
    )
    .0
}

fn menu_rows(kind: MenuKind, items: &[&MenuItem], inner_width: usize) -> Vec<PickRow> {
    let path_width = PickColumns::of(&[], inner_width).name_width();
    items
        .iter()
        .enumerate()
        .map(|(position, item)| {
            let (name, detail, about) = match kind {
                MenuKind::Commands => (item.name.clone(), item.description.clone(), String::new()),
                MenuKind::Files => {
                    let end_of_path = truncate_start(&item.name, path_width);
                    let is_cut = end_of_path != item.name;
                    let whole_path = if is_cut {
                        item.name.clone()
                    } else {
                        String::new()
                    };
                    (end_of_path, String::new(), whole_path)
                }
            };
            PickRow {
                name,
                detail,
                detail_color: None,
                about,
                target: HitTarget::CompletionItem(position),
            }
        })
        .collect()
}

fn key_hints(kind: MenuKind, selected: Option<&MenuItem>) -> Vec<(&'static str, String)> {
    let close = ("esc", tr(strings::HINT_CLOSE));
    if kind == MenuKind::Files {
        return vec![("enter", tr(strings::HINT_INSERT)), close];
    }
    let args = selected.map_or(ArgShape::None, |item| {
        commands::find(item.command_name()).map_or(ArgShape::OptionalText, |command| command.args)
    });
    let run = ("enter", tr(strings::HINT_RUN));
    match args {
        ArgShape::Text => vec![("enter", tr(strings::HINT_ADD_TEXT)), close],
        ArgShape::None => vec![run, close],
        ArgShape::OptionalText | ArgShape::Selection | ArgShape::ChoiceThenText => {
            vec![run, ("tab", tr(strings::HINT_ADD_TEXT)), close]
        }
    }
}
