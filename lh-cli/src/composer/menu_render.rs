use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph},
};

use crate::{
    app::state::AppState,
    commands::{self, ArgShape},
    theme::Theme,
    ui::{
        HitMap, HitTarget, KeyHint, PanelSpec, PanelTone, PickColumns, PickRow, PickRows,
        ScrollZone, ScrollbarZone, draw_muted_lines, draw_pick_rows, fill_focused_row, glyphs,
        render_action_bar, render_section_box, split_top, tr, truncate_ellipsis, truncate_start,
        viewport::LineWindowView,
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
    if items.is_empty() || composer_area.y == 0 || composer_area.width < 4 {
        return;
    }
    let room = (composer_area.y as usize).saturating_sub(FRAME_AND_FOOTER_HEIGHT);
    if room == 0 || composer_area.width < SMALLEST_WIDTH {
        draw_compact_menu(frame, menu, &items, composer_area, theme, hit_map);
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

fn draw_compact_menu(
    frame: &mut Frame<'_>,
    menu: &Menu,
    items: &[&MenuItem],
    composer_area: Rect,
    theme: &Theme,
    hit_map: &mut HitMap,
) {
    let available = composer_area.y as usize;
    let show_footer = available >= 3 && composer_area.width >= SMALLEST_WIDTH;
    let list_budget = available.saturating_sub(usize::from(show_footer)).max(1);
    let list_height = items.len().min(list_budget);
    let height = (list_height + usize::from(show_footer)) as u16;
    let area = Rect::new(
        composer_area.x,
        composer_area.y - height,
        composer_area.width,
        height,
    );
    frame.render_widget(Clear, area);
    if theme.surface_raised != Color::Reset {
        frame.render_widget(
            Block::default().style(Style::default().bg(theme.surface_raised)),
            area,
        );
    }
    hit_map.push_selection_region(area);
    hit_map.push_scroll_zone(area, ScrollZone::CompletionMenu);
    let selected = menu.selection.selected_position();
    let width = area.width as usize;
    let start = menu
        .scroll_offset
        .unwrap_or_else(|| (selected + 1).saturating_sub(list_height))
        .min(items.len().saturating_sub(list_height));
    let mut lines = Vec::with_capacity(list_height);
    for (offset, item) in items.iter().skip(start).take(list_height).enumerate() {
        let position = start + offset;
        let focused = position == selected;
        let gutter = if focused {
            glyphs::FOCUS_GUTTER
        } else {
            glyphs::EMPTY_GUTTER
        };
        let label = match menu.kind {
            MenuKind::Commands if !item.description.is_empty() && width > 20 => {
                format!("{}  {}", item.name, item.description)
            }
            MenuKind::Commands => item.name.clone(),
            MenuKind::Files => truncate_start(&item.name, width.saturating_sub(2).max(1)),
        };
        let fitted = truncate_ellipsis(&label, width.saturating_sub(2).max(1));
        let spans = vec![
            Span::styled(
                gutter,
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                fitted,
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(if focused {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
        ];
        lines.push(Line::from(if focused {
            fill_focused_row(spans, width, theme)
        } else {
            spans
        }));
        hit_map.push_target(
            Rect::new(area.x, area.y.saturating_add(offset as u16), area.width, 1),
            HitTarget::CompletionItem(position),
        );
    }
    frame.render_widget(
        Paragraph::new(lines),
        Rect::new(area.x, area.y, area.width, list_height as u16),
    );
    if show_footer {
        let hints = key_hints(menu.kind, items.get(selected).copied());
        let hints: Vec<KeyHint<'_>> = hints
            .iter()
            .map(|(key, label)| KeyHint { key, label })
            .collect();
        let footer_area = Rect::new(area.x, area.y + list_height as u16, area.width, 1);
        let footer = render_action_bar(&hints, footer_area.width as usize, theme);
        frame.render_widget(footer, footer_area);
        hit_map.push_selection_region(footer_area);
    }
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
