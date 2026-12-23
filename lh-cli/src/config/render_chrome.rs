use ratatui::{Frame, layout::Rect, widgets::Paragraph};

use super::{
    model::{ConfigEdit, ConfigItemAction, ConfigOutcome, ConfigPageId, ConfigPane, ConfigRoute},
    pages_core::build_page_items,
    render_edit::{ModelListViewport, build_edit_window},
    render_list::{build_items_window, build_rail_window},
    surface::ConfigSurface,
};
use crate::{
    theme::Theme,
    ui::viewport::{LineWindow, draw_line_window},
    ui::{
        Callout, CalloutTone, HitMap, HitTarget, KeyHint, OverlayInputMetrics, PanelSpec,
        PanelTone, ScreenFrame, ScrollZone, ScrollbarZone, build_breadcrumb_spans,
        render_action_bar_with_hits, render_callout, render_chip_group_with_hits,
        render_screen_with_metrics_hits, render_scrollbar, render_split_panes,
        title_row_right_start, tr, tr_replace,
    },
};

const RAIL_WIDTH: u16 = 24;

fn dimmed_theme(theme: &Theme) -> Theme {
    let mut dimmed = theme.clone();
    dimmed.text = theme.text_muted;
    dimmed.text_strong = theme.text_muted;
    dimmed.accent = theme.text_muted;
    dimmed.title = theme.text_muted;
    dimmed.row_focus_bg = ratatui::style::Color::Reset;
    dimmed
}

pub fn draw_config_screen(
    frame: &mut Frame,
    area: Rect,
    surface: &ConfigSurface,
    theme: &Theme,
    hit_map: &mut HitMap,
    dragging: Option<ScrollbarZone>,
) -> Option<OverlayInputMetrics> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let width = area.width as usize;
    let is_split = area.width >= 100;
    let breadcrumbs_owned = breadcrumbs(surface, is_split);
    let breadcrumbs: Vec<&str> = breadcrumbs_owned.iter().map(String::as_str).collect();
    let scope_index = match surface.target_scope {
        lh_core::api::config::WriteScope::Project => 0,
        lh_core::api::config::WriteScope::Global => 1,
    };
    let scope_label = tr(super::strings::ACTION_SCOPE);
    let scope_chips = render_chip_group_with_hits(
        &scope_label,
        &["[project]", "[global]"],
        scope_index,
        Some("ctrl+s"),
        theme,
    );
    let hint_pairs = build_action_hints(surface, is_split);
    let hints: Vec<KeyHint> = hint_pairs
        .iter()
        .map(|(key, label)| KeyHint {
            key,
            label: label.as_str(),
        })
        .collect();
    let action_bar = render_action_bar_with_hits(&hints, width, theme);
    let base = render_screen_with_metrics_hits(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &breadcrumbs,
            right_chips: scope_chips.spans.clone(),
            body: Vec::new(),
            callout: None,
            bottom_line: action_bar.line.clone(),
            scroll: 0,
        },
        theme,
        hit_map,
    );

    let title_spans = build_breadcrumb_spans(&breadcrumbs, theme);
    let scope_right_start = title_row_right_start(&title_spans, &scope_chips.spans, width);
    if let Some(right_start) = scope_right_start {
        register_scope_hits(
            area.x,
            base.title_row_y,
            &scope_chips.ranges,
            right_start,
            hit_map,
        );
    }
    if area.height >= 3 {
        register_action_hits(area, base.bottom_row_y, &action_bar, hit_map);
    }

    let mut content_area = base.body_area;
    if content_area.height == 0 {
        return None;
    }
    if let Some((tone, title, body)) = build_callout(surface, is_split) {
        let callout = Callout {
            tone,
            title: title.as_deref(),
            body: &body,
        };
        let lines = render_callout(&callout, width, theme);
        let height = lines.len().min(content_area.height as usize) as u16;
        frame.render_widget(
            Paragraph::new(lines),
            Rect::new(content_area.x, content_area.y, content_area.width, height),
        );
        let consumed = height.saturating_add(1).min(content_area.height);
        content_area = Rect::new(
            content_area.x,
            content_area.y.saturating_add(consumed),
            content_area.width,
            content_area.height.saturating_sub(consumed),
        );
    }
    if content_area.height < 3 {
        return None;
    }

    if is_split {
        draw_split_content(frame, content_area, surface, theme, hit_map, dragging)
    } else {
        draw_narrow_content(frame, content_area, surface, theme, hit_map, dragging)
    }
}

fn breadcrumbs(surface: &ConfigSurface, is_split: bool) -> Vec<String> {
    let active_page = surface.active_rail_page();
    let slot_label = match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => Some(picker.slot.label()),
        Some(ConfigEdit::ExtensionDrawer(drawer)) => Some(drawer.extension_name.clone()),
        _ => None,
    };
    match &surface.route {
        ConfigRoute::Hub if is_split => {
            vec![
                "lh".to_owned(),
                tr(super::strings::BREADCRUMB_CONFIG),
                active_page.title(),
            ]
        }
        ConfigRoute::Hub => vec!["lh".to_owned(), tr(super::strings::BREADCRUMB_CONFIG)],
        ConfigRoute::Page(page) => match slot_label {
            Some(slot) => vec![
                "lh".to_owned(),
                tr(super::strings::BREADCRUMB_CONFIG),
                page.title(),
                slot,
            ],
            None => vec![
                "lh".to_owned(),
                tr(super::strings::BREADCRUMB_CONFIG),
                page.title(),
            ],
        },
    }
}

fn register_scope_hits(
    area_x: u16,
    row: u16,
    ranges: &[(usize, usize, usize)],
    right_start: usize,
    hit_map: &mut HitMap,
) {
    for (start, end, index) in ranges {
        hit_map.push_target(
            Rect::new(
                area_x.saturating_add((right_start + start).min(u16::MAX as usize) as u16),
                row,
                end.saturating_sub(*start).min(u16::MAX as usize) as u16,
                1,
            ),
            HitTarget::ConfigScope(*index),
        );
    }
}

fn register_action_hits(
    area: Rect,
    row: u16,
    action_bar: &crate::ui::RenderedActionBar,
    hit_map: &mut HitMap,
) {
    for (start, end, index) in &action_bar.hint_ranges {
        hit_map.push_target(
            Rect::new(
                area.x.saturating_add(*start),
                row,
                end.saturating_sub(*start),
                1,
            ),
            HitTarget::ActionHint(*index),
        );
    }
}

fn draw_split_content(
    frame: &mut Frame,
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
    let rail_title = tr(super::strings::TITLE_CONFIG);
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
    let body_title = body_title(surface, true);
    let (body_inner, _) = crate::ui::render_section_box(
        frame,
        split.right,
        &PanelSpec {
            title: Some(&body_title),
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
        surface.rail_scroll,
        ScrollZone::ConfigRail,
        ScrollbarZone::ConfigRail,
        hit_map,
        dragging == Some(ScrollbarZone::ConfigRail),
        theme,
    );

    let body_width = body_inner.width as usize;
    let viewport_height = body_inner.height as usize;
    let (window, model_list) = if surface.edit.is_some() {
        build_edit_window(
            surface,
            body_width.saturating_sub(1).max(1),
            viewport_height,
            body_theme,
        )
    } else if surface.route == ConfigRoute::Hub {
        let preview = build_page_items(surface.active_rail_page(), &surface.snapshot);
        let preview_selectable: Vec<usize> = preview
            .iter()
            .enumerate()
            .filter_map(|(index, item)| item.is_selectable().then_some(index))
            .collect();
        (
            build_items_window(
                &preview,
                &preview_selectable,
                None,
                false,
                body_width.saturating_sub(1).max(1),
                body_theme,
                None,
            ),
            None,
        )
    } else {
        (
            build_items_window(
                &surface.items,
                &surface.selectable_items,
                Some(surface.selection.selected_position()),
                surface.pane == ConfigPane::Body,
                body_width.saturating_sub(1).max(1),
                body_theme,
                surface.inline_choice.as_ref(),
            ),
            None,
        )
    };
    let scroll = if surface.edit.is_some() {
        surface.editor_scroll
    } else {
        surface.body_scroll
    };
    let rendered = draw_line_window(
        frame,
        body_inner,
        &window,
        scroll,
        ScrollZone::ConfigBody,
        ScrollbarZone::ConfigBody,
        hit_map,
        dragging == Some(ScrollbarZone::ConfigBody),
        theme,
    );
    register_model_list_viewport(
        frame,
        body_inner,
        &rendered,
        model_list,
        hit_map,
        dragging == Some(ScrollbarZone::ConfigModelList),
        theme,
    );
    cursor_metrics(body_inner, &window, rendered.cursor_row, surface)
}

fn draw_narrow_content(
    frame: &mut Frame,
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
                &surface.items,
                &surface.selectable_items,
                Some(surface.selection.selected_position()),
                true,
                width.saturating_sub(1).max(1),
                theme,
                surface.inline_choice.as_ref(),
            ),
            None,
        )
    };
    let scroll = if surface.edit.is_some() {
        surface.editor_scroll
    } else {
        surface.body_scroll
    };
    let rendered = draw_line_window(
        frame,
        inner,
        &window,
        scroll,
        ScrollZone::ConfigBody,
        ScrollbarZone::ConfigBody,
        hit_map,
        dragging == Some(ScrollbarZone::ConfigBody),
        theme,
    );
    register_model_list_viewport(
        frame,
        inner,
        &rendered,
        model_list,
        hit_map,
        dragging == Some(ScrollbarZone::ConfigModelList),
        theme,
    );
    cursor_metrics(inner, &window, rendered.cursor_row, surface)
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
    frame: &mut Frame,
    area: Rect,
    rendered: &crate::ui::viewport::RenderedWindow,
    model_list: Option<ModelListViewport>,
    hit_map: &mut HitMap,
    dragging: bool,
    theme: &Theme,
) {
    let Some(model_list) = model_list else {
        return;
    };
    if model_list.total_items <= model_list.height || model_list.height == 0 {
        return;
    }
    let list_end = model_list.start_line.saturating_add(model_list.height);
    let viewport_end = rendered.offset.saturating_add(area.height as usize);
    let visible_start = model_list.start_line.max(rendered.offset);
    let visible_end = list_end.min(viewport_end);
    if visible_end <= visible_start {
        return;
    }
    let row = area
        .y
        .saturating_add(visible_start.saturating_sub(rendered.offset) as u16);
    let height = (visible_end - visible_start).min(u16::MAX as usize) as u16;
    let width = model_list.width.min(area.width as usize);
    if width < 3 {
        return;
    }
    let track_x = area.x.saturating_add(width.saturating_sub(2) as u16);
    let track = Rect::new(track_x, row, 1, height);
    if let Some(scrollbar) = render_scrollbar(
        frame,
        track,
        crate::ui::ScrollbarState {
            total_items: model_list.total_items,
            viewport_items: model_list.height,
            offset: model_list.offset,
        },
        theme,
        dragging,
    ) {
        hit_map.push_scrollbar(ScrollbarZone::ConfigModelList, scrollbar, model_list.height);
    }
    hit_map.push_selection_region(Rect::new(
        area.x.saturating_add(1),
        row,
        width.saturating_sub(3).min(u16::MAX as usize) as u16,
        height,
    ));
    hit_map.push_scroll_zone(
        Rect::new(area.x, row, width.min(u16::MAX as usize) as u16, height),
        ScrollZone::ConfigModelList,
    );
}

fn body_title(surface: &ConfigSurface, is_split: bool) -> String {
    match &surface.route {
        ConfigRoute::Hub if is_split => surface.active_rail_page().title(),
        ConfigRoute::Hub => tr(super::strings::TITLE_CONFIG),
        ConfigRoute::Page(page) => page.title(),
    }
}

fn build_callout(
    surface: &ConfigSurface,
    is_split: bool,
) -> Option<(CalloutTone, Option<String>, String)> {
    if let Some(message) = &surface.message {
        let tone = if surface.message_is_error {
            CalloutTone::Warning
        } else {
            CalloutTone::Info
        };
        return Some((tone, None, message.clone()));
    }
    match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => {
            return Some((
                CalloutTone::Info,
                None,
                picker.slot.description().to_owned(),
            ));
        }
        Some(ConfigEdit::ExtensionDrawer(drawer)) => {
            if let Some(note) = &drawer.validation_note {
                return Some((CalloutTone::Info, None, note.clone()));
            }
            return None;
        }
        Some(ConfigEdit::ConfirmRevoke(_)) => {
            return Some((
                CalloutTone::Warning,
                None,
                tr(super::strings::PROMPT_CONFIRM_REVOKE),
            ));
        }
        Some(_) => return None,
        None => {}
    }

    if is_split && surface.pane == ConfigPane::Rail {
        return Some((
            CalloutTone::Info,
            None,
            surface.active_rail_page().summary(),
        ));
    }

    let selected = surface.selected_item()?;
    let mut body = selected.description.clone();
    match &selected.action {
        ConfigItemAction::PickModelSlot(slot) => {
            if let Some(model_ref) = crate::models::resolve_slot(*slot, &surface.snapshot.keys).model
            {
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(&format!("{}: {model_ref}", selected.label));
            }
        }
        _ if crate::ui::display_width(&selected.value) > 24 => {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(&format!("{}: {}", selected.label, selected.value));
        }
        _ => {}
    }
    if surface.route == ConfigRoute::Page(ConfigPageId::Approvals)
        && matches!(
            &selected.action,
            ConfigItemAction::PickChoice { key, .. } if key == "approval.mode"
        )
        && let Some(range) = &surface.snapshot.sandbox_range
        && !range.is_empty()
    {
        let details = range.join("; ");
        body.push_str(&tr_replace(
            super::strings::CALLOUT_SANDBOX,
            &[("{details}", &details)],
        ));
    }
    if body.is_empty() {
        return None;
    }
    let tone = if selected.warning {
        CalloutTone::Warning
    } else {
        CalloutTone::Info
    };
    Some((tone, None, body))
}

fn build_action_hints(surface: &ConfigSurface, is_split: bool) -> Vec<(&'static str, String)> {
    match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => {
            if picker.in_effort_stage() {
                return vec![
                    ("←→", tr(super::strings::ACTION_CHOOSE)),
                    ("enter", tr(super::strings::ACTION_SAVE)),
                    ("ctrl+s", tr(super::strings::ACTION_SCOPE)),
                    ("esc", tr(super::strings::ACTION_BACK_TO_MODELS)),
                ];
            }
            let enter_label = if picker.is_inherit_selected() {
                tr(super::strings::ACTION_INHERIT)
            } else if picker.highlighted_supports_reasoning() {
                tr(super::strings::ACTION_NEXT_EFFORT)
            } else {
                tr(super::strings::ACTION_SELECT)
            };
            vec![
                ("↑↓", tr(super::strings::ACTION_MOVE)),
                ("enter", enter_label),
                ("ctrl+s", tr(super::strings::ACTION_SCOPE)),
                ("esc", tr(super::strings::ACTION_BACK)),
            ]
        }
        Some(ConfigEdit::ExtensionDrawer(drawer)) => {
            if drawer.is_editing_text() {
                vec![
                    ("←→", tr(super::strings::ACTION_MOVE)),
                    ("enter", tr(super::strings::ACTION_SELECT)),
                    ("esc", tr(super::strings::ACTION_CANCEL)),
                ]
            } else {
                vec![
                    ("↑↓", tr(super::strings::ACTION_MOVE)),
                    ("←→", tr(super::strings::ACTION_PANE_VALUE)),
                    ("enter", tr(super::strings::ACTION_EDIT)),
                    ("ctrl+s", tr(super::strings::ACTION_SCOPE)),
                    ("esc", tr(super::strings::EXT_ACTION_DONE)),
                ]
            }
        }
        Some(ConfigEdit::ConfirmRevoke(_)) => {
            vec![
                ("enter", tr(super::strings::ACTION_CONFIRM)),
                ("esc", tr(super::strings::ACTION_CANCEL)),
            ]
        }
        Some(_) => vec![
            ("enter", tr(super::strings::ACTION_SAVE)),
            ("ctrl+s", tr(super::strings::ACTION_SCOPE)),
            ("esc", tr(super::strings::ACTION_BACK)),
        ],
        None => {
            let mut hints = vec![
                ("tab", tr(super::strings::ACTION_SECTIONS)),
                ("↑↓", tr(super::strings::ACTION_MOVE)),
            ];
            if is_split {
                hints.push(("←→", tr(super::strings::ACTION_PANE_VALUE)));
            }
            if surface.pane == ConfigPane::Rail {
                hints.push(("enter", tr(super::strings::ACTION_OPEN)));
            } else if let Some(selected) = surface.selected_item() {
                let enter_label = match &selected.action {
                    ConfigItemAction::PickModelSlot(_) => {
                        if selected.inherited {
                            Some(tr(super::strings::ACTION_OVERRIDE))
                        } else {
                            Some(tr(super::strings::ACTION_CHANGE))
                        }
                    }
                    ConfigItemAction::ToggleBool { .. }
                    | ConfigItemAction::ToggleToolInList { .. } => {
                        Some(tr(super::strings::ACTION_TOGGLE))
                    }
                    ConfigItemAction::UseAllInstalled { key } => {
                        if matches!(surface.use_all_installed_outcome(key), ConfigOutcome::None) {
                            None
                        } else {
                            Some(tr(super::strings::ACTION_RESET))
                        }
                    }
                    ConfigItemAction::OpenPage(_) => Some(tr(super::strings::ACTION_OPEN)),
                    ConfigItemAction::RevokeGrant(_) => Some(tr(super::strings::ACTION_REVOKE)),
                    ConfigItemAction::AddExtension | ConfigItemAction::AddModelProtocolOverride => {
                        Some(tr(super::strings::ACTION_ADD))
                    }
                    ConfigItemAction::OpenExtensionConfig(_) => {
                        Some(tr(super::strings::EXT_ACTION_CONFIGURE))
                    }
                    ConfigItemAction::ToggleExtensionEnabled { .. } => {
                        Some(tr(super::strings::ACTION_TOGGLE))
                    }
                    ConfigItemAction::EditText { .. }
                    | ConfigItemAction::PickChoice { .. }
                    | ConfigItemAction::PickModelProtocol { .. } => {
                        Some(tr(super::strings::ACTION_EDIT))
                    }
                    ConfigItemAction::InfoOnly
                    | ConfigItemAction::SectionHeader
                    | ConfigItemAction::SelectOnly => None,
                };
                if let Some(label) = enter_label {
                    hints.push(("enter", label));
                }
                if selected.reset_key.is_some() {
                    let reset_label =
                        if matches!(selected.action, ConfigItemAction::PickModelSlot(_)) {
                            tr(super::strings::ACTION_INHERIT)
                        } else {
                            tr(super::strings::ACTION_RESET)
                        };
                    hints.push(("ctrl+r", reset_label));
                }
            }

            let esc_label = match &surface.route {
                ConfigRoute::Hub => tr(super::strings::ACTION_CLOSE),
                ConfigRoute::Page(page) if surface.onboarding_entry_page == Some(*page) => {
                    tr(super::strings::ACTION_CLOSE)
                }
                ConfigRoute::Page(_) if is_split && surface.pane == ConfigPane::Rail => {
                    tr(super::strings::ACTION_CLOSE)
                }
                ConfigRoute::Page(_) => tr(super::strings::ACTION_BACK),
            };
            hints.push(("esc", esc_label));
            hints
        }
    }
}

pub fn config_hint_key(
    surface: &ConfigSurface,
    is_split: bool,
    index: usize,
) -> Option<&'static str> {
    build_action_hints(surface, is_split)
        .get(index)
        .map(|hint| hint.0)
}
