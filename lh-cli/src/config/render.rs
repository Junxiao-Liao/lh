use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    external_agent_form::ExternalAgentStep,
    pages::{ConfigItem, ConfigItemAction, ConfigPageGroup, ConfigPageId, ConfigRoute, build_page_items},
    strings::EMPTY,
    surface::{ConfigEdit, ConfigPane, ConfigSurface},
};
use crate::{
    composer::Editor,
    models::{ModelEffortFocus, render_model_effort_body},
    selection::Selection,
    theme::Theme,
    transcript::display_width,
    ui::{
        Callout, CalloutTone, KeyHint, KvRow, ScreenFrame, glyphs, render_action_bar,
        render_callout, render_chip_group, render_kv_row, render_screen, render_section_header,
        truncate_ellipsis,
    },
};

const RAIL_WIDTH: usize = 22;
const SPLIT_GAP: usize = 2;

pub fn draw_config_screen(
    frame: &mut Frame,
    area: Rect,
    surface: &ConfigSurface,
    theme: &Theme,
) -> Option<(u16, u16, usize)> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let width = area.width as usize;
    let is_split = area.width >= 100 && !(surface.route == ConfigRoute::Hub && !surface.filter_editor.is_empty());

    let active_page = surface.active_rail_page();
    let slot_label = match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => Some(picker.slot.label()),
        _ => None,
    };
    let breadcrumbs_owned: Vec<String> = match &surface.route {
        ConfigRoute::Hub if is_split => vec![
            "lh".to_owned(),
            "config".to_owned(),
            active_page.title().to_owned(),
        ],
        ConfigRoute::Hub => vec!["lh".to_owned(), "config".to_owned()],
        ConfigRoute::Page(page) => match slot_label {
            Some(slot) => vec![
                "lh".to_owned(),
                "config".to_owned(),
                page.title().to_owned(),
                slot.to_owned(),
            ],
            None => vec!["lh".to_owned(), "config".to_owned(), page.title().to_owned()],
        },
        ConfigRoute::Extension(name) => vec![
            "lh".to_owned(),
            "config".to_owned(),
            "Extensions".to_owned(),
            name.clone(),
        ],
    };
    let breadcrumbs: Vec<&str> = breadcrumbs_owned.iter().map(String::as_str).collect();

    let scope_idx = match surface.target_scope {
        lh_core::WriteScope::Project => 0,
        lh_core::WriteScope::Global => 1,
    };
    let right_chips = render_chip_group(
        "scope",
        &["project", "global"],
        scope_idx,
        Some("ctrl+s"),
        theme,
    );

    let callout_owned = build_callout(surface, is_split);
    let callout_ref = callout_owned.as_ref().map(|(tone, title, body)| Callout {
        tone: *tone,
        title: title.as_deref(),
        body: body.as_str(),
    });
    let callout_rows = callout_ref
        .as_ref()
        .map(|c| render_callout(c, width, theme).len() + 1)
        .unwrap_or(0);
    let middle_height = (area.height as usize).saturating_sub(4);
    let body_budget = middle_height.saturating_sub(callout_rows).max(4);

    let (body, cursor) = if is_split {
        let right_width = width.saturating_sub(RAIL_WIDTH + SPLIT_GAP).max(20);
        let rail_lines = render_left_rail(surface, theme);
        let (right_lines, right_cursor) =
            render_right_content(surface, right_width, body_budget, true, theme);
        let merged = merge_panes(&rail_lines, &right_lines, RAIL_WIDTH, SPLIT_GAP);
        let mapped_cursor = right_cursor.map(|(line_idx, prefix_cols)| {
            (
                area.y + 2 + line_idx as u16,
                area.x + (RAIL_WIDTH + SPLIT_GAP) as u16,
                prefix_cols,
            )
        });
        (merged, mapped_cursor)
    } else {
        let (lines, rel_cursor) = render_right_content(surface, width, body_budget, false, theme);
        let mapped_cursor = rel_cursor
            .map(|(line_idx, prefix_cols)| (area.y + 2 + line_idx as u16, area.x, prefix_cols));
        (lines, mapped_cursor)
    };

    let hints = build_action_hints(surface, is_split);
    let bottom_line = render_action_bar(&hints, true, width, theme);

    render_screen(
        frame,
        area,
        ScreenFrame {
            breadcrumbs: &breadcrumbs,
            right_chips,
            body,
            callout: callout_ref,
            bottom_line,
            scroll: 0,
        },
        theme,
    );

    cursor
}

fn render_left_rail(surface: &ConfigSurface, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let rail_focused = surface.pane == ConfigPane::Rail && surface.edit.is_none();
    let selected_page = match &surface.route {
        ConfigRoute::Page(page) => *page,
        ConfigRoute::Extension(_) => ConfigPageId::Extensions,
        ConfigRoute::Hub => surface.active_rail_page(),
    };

    for (group_idx, &group) in ConfigPageGroup::ALL.iter().enumerate() {
        if group_idx > 0 {
            lines.push(Line::default());
        }
        lines.push(render_section_header(group.title(), theme));
        for &page in ConfigPageId::ALL {
            if page.group() != group {
                continue;
            }
            let is_current = page == selected_page;
            let gutter = if is_current {
                let color = if rail_focused {
                    theme.accent
                } else {
                    theme.text_muted
                };
                Span::styled(
                    glyphs::FOCUS_GUTTER,
                    Style::default().fg(color).add_modifier(Modifier::BOLD),
                )
            } else {
                Span::raw(glyphs::EMPTY_GUTTER)
            };
            let label_style = if is_current {
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text_muted)
            };
            let label = truncate_ellipsis(page.title(), RAIL_WIDTH.saturating_sub(2));
            lines.push(Line::from(vec![gutter, Span::styled(label, label_style)]));
        }
    }
    lines
}

fn render_right_content(
    surface: &ConfigSurface,
    width: usize,
    budget: usize,
    is_split: bool,
    theme: &Theme,
) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
    match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => {
            let list_budget = budget.saturating_sub(4).max(3);
            render_model_effort_body(picker, width, list_budget, true, theme)
        }
        Some(ConfigEdit::NewKey { editor }) => {
            let mut lines = vec![
                render_section_header("SET RAW KEY", theme),
                Line::from(Span::styled(
                    format!(
                        "{}{}",
                        glyphs::EMPTY_GUTTER,
                        t!(super::strings::NEW_KEY_PROMPT)
                    ),
                    Style::default().fg(theme.text_muted),
                )),
                Line::default(),
            ];
            let line_idx = lines.len();
            lines.push(render_edit_field("key", editor, false, width, theme));
            (lines, Some((line_idx, 7)))
        }
        Some(ConfigEdit::Value { key, label, editor }) => {
            let mut lines = vec![
                Line::from(vec![
                    Span::raw(glyphs::EMPTY_GUTTER),
                    Span::styled(
                        label.clone(),
                        Style::default()
                            .fg(theme.text_strong)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!("  {key}"), Style::default().fg(theme.text_faint)),
                ]),
                Line::default(),
            ];
            let line_idx = lines.len();
            lines.push(render_edit_field("value", editor, false, width, theme));
            (lines, Some((line_idx, 9)))
        }
        Some(ConfigEdit::Choice {
            key,
            label,
            selection,
            filter_editor,
        }) => {
            let mut lines = vec![Line::from(vec![
                Span::raw(glyphs::EMPTY_GUTTER),
                Span::styled(
                    label.clone(),
                    Style::default()
                        .fg(theme.text_strong)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("  {key}"), Style::default().fg(theme.text_faint)),
            ])];
            let filter_idx = lines.len();
            lines.push(render_edit_field(
                "filter",
                filter_editor,
                false,
                width,
                theme,
            ));
            lines.push(Line::default());
            lines.extend(render_choice_list(
                selection,
                budget.saturating_sub(4).max(3),
                theme,
            ));
            (lines, Some((filter_idx, 10)))
        }
        Some(ConfigEdit::ExternalAgent(form)) => {
            let step_num = match form.step {
                ExternalAgentStep::Name => 1,
                ExternalAgentStep::Command => 2,
                ExternalAgentStep::Args => 3,
                ExternalAgentStep::Env => 4,
                ExternalAgentStep::Description => 5,
            };
            let prompt = match form.step {
                ExternalAgentStep::Name => "Short name (for example claude or codex):",
                ExternalAgentStep::Command => {
                    "Executable command (for example claude-agent-acp or codex-acp):"
                }
                ExternalAgentStep::Args => {
                    "Optional CLI arguments (space-separated or JSON array; blank for none):"
                }
                ExternalAgentStep::Env => {
                    "Optional extra env vars (KEY=VAL,KEY2=VAL2 or JSON object; blank for none):"
                }
                ExternalAgentStep::Description => {
                    "Optional description shown to the parent model (enter saves):"
                }
            };
            let mut lines = vec![
                render_section_header(&format!("ADD EXTERNAL ACP AGENT · {step_num} OF 5"), theme),
                Line::from(Span::styled(
                    format!("{}{prompt}", glyphs::EMPTY_GUTTER),
                    Style::default().fg(theme.text_muted),
                )),
                Line::default(),
            ];
            let input_idx = lines.len();
            lines.push(render_edit_field(
                "value",
                form.active_editor(),
                false,
                width,
                theme,
            ));
            if let Some(error) = &form.error {
                lines.push(Line::default());
                lines.push(Line::from(Span::styled(
                    format!("{}{} {error}", glyphs::EMPTY_GUTTER, glyphs::FAIL),
                    Style::default().fg(theme.error),
                )));
            }
            (lines, Some((input_idx, 9)))
        }
        Some(ConfigEdit::ConfirmRevoke(entry)) => {
            let lines = vec![
                render_section_header("CONFIRM REVOKE", theme),
                Line::from(Span::styled(
                    format!(
                        "{}{} Revoke [{}] {}?",
                        glyphs::EMPTY_GUTTER,
                        glyphs::WARN,
                        super::grants::scope_label(entry.scope),
                        entry.label
                    ),
                    Style::default()
                        .fg(theme.warning)
                        .add_modifier(Modifier::BOLD),
                )),
            ];
            (lines, None)
        }
        Some(ConfigEdit::ConfirmRemoveExternal { name }) => {
            let lines = vec![
                render_section_header("CONFIRM REMOVE", theme),
                Line::from(Span::styled(
                    format!(
                        "{}{} Remove external ACP subagent '{name}'?",
                        glyphs::EMPTY_GUTTER,
                        glyphs::WARN
                    ),
                    Style::default()
                        .fg(theme.warning)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    format!(
                        "{}Resets subagents.external.{name}.* in {} scope.",
                        glyphs::EMPTY_GUTTER,
                        surface.target_scope.as_str()
                    ),
                    Style::default().fg(theme.text_muted),
                )),
            ];
            (lines, None)
        }
        None => {
            let show_filter = surface.pane == ConfigPane::Body || !is_split || !surface.filter_editor.is_empty();
            let mut lines = Vec::new();
            let mut cursor = None;
            if show_filter {
                let label = if surface.route == ConfigRoute::Hub && !is_split {
                    "search"
                } else {
                    "filter"
                };
                let prefix_cols = 2 + label.len() + 2;
                let filter_line_idx = lines.len();
                lines.push(render_edit_field(
                    label,
                    &surface.filter_editor,
                    surface.pane == ConfigPane::Body || !is_split,
                    width,
                    theme,
                ));
                cursor = Some((filter_line_idx, prefix_cols));
                lines.push(Line::default());
            }

            let list_budget = budget.saturating_sub(lines.len()).max(3);
            if is_split && surface.route == ConfigRoute::Hub && surface.filter_editor.is_empty() {
                let preview_items = build_page_items(surface.active_rail_page(), &surface.snapshot);
                lines.extend(render_items_windowed(
                    &preview_items,
                    None,
                    None,
                    width,
                    list_budget,
                    theme,
                ));
            } else if surface.selection.is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("{}{}", glyphs::EMPTY_GUTTER, t!(EMPTY)),
                    Style::default().fg(theme.text_faint),
                )));
            } else {
                let visible = surface.selection.visible();
                let focused_pos = if surface.pane == ConfigPane::Body || !is_split {
                    Some(surface.selection.selected_position())
                } else {
                    None
                };
                lines.extend(render_items_windowed(
                    &surface.items,
                    Some(&visible),
                    focused_pos,
                    width,
                    list_budget,
                    theme,
                ));
            }
            (lines, cursor)
        }
    }
}

fn render_items_windowed(
    items: &[ConfigItem],
    visible: Option<&[(usize, &str)]>,
    focused_pos: Option<usize>,
    width: usize,
    max_rows: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let all_indices: Vec<usize> = match visible {
        Some(vis) => vis.iter().map(|(idx, _)| *idx).collect(),
        None => (0..items.len()).collect(),
    };

    let label_width = all_indices
        .iter()
        .filter_map(|idx| items.get(*idx))
        .filter(|item| !item.is_section_header())
        .map(|item| {
            display_width(item.prefix.unwrap_or("")) + display_width(&item.label) + 2
        })
        .max()
        .unwrap_or(14)
        .clamp(14, 24);

    let mut rendered: Vec<Line<'static>> = Vec::new();
    let mut focused_line = 0usize;
    let mut is_first_row = true;

    for (pos, idx) in all_indices.iter().enumerate() {
        let Some(item) = items.get(*idx) else {
            continue;
        };
        if item.is_section_header() {
            if !is_first_row {
                rendered.push(Line::default());
            }
            rendered.push(render_section_header(&item.label, theme));
            is_first_row = false;
            continue;
        }
        is_first_row = false;
        let is_focused = focused_pos == Some(pos);
        if is_focused {
            focused_line = rendered.len();
        }
        let muted_value = matches!(
            item.value.as_str(),
            "(unset)" | "none" | "none found" | "none installed"
        ) || item.value.ends_with("off");
        let row = KvRow {
            label: &item.label,
            value: &item.value,
            meta: item.meta.as_deref().unwrap_or(""),
            inherited: item.inherited,
            focused: is_focused,
            muted_value,
            prefix: item.prefix,
        };
        let mut line = render_kv_row(&row, label_width, width, theme);
        if item.warning {
            tint_warning_meta(&mut line, theme);
        }
        rendered.push(line);
    }

    let total_lines = rendered.len();
    if total_lines <= max_rows || max_rows == 0 {
        return rendered;
    }
    let count = max_rows.saturating_sub(1).max(1);
    let half = count / 2;
    let start = focused_line
        .saturating_sub(half)
        .min(total_lines.saturating_sub(count));
    let mut window: Vec<Line<'static>> = rendered.into_iter().skip(start).take(count).collect();
    let end = (start + count).min(total_lines);
    window.push(Line::from(Span::styled(
        format!(
            "{}showing {}-{end} of {total_lines}",
            glyphs::EMPTY_GUTTER,
            start + 1
        ),
        Style::default().fg(theme.text_faint),
    )));
    window
}

fn tint_warning_meta(line: &mut Line<'static>, theme: &Theme) {
    if let Some(last) = line.spans.last_mut()
        && last.content.contains("not found")
    {
        last.style = Style::default().fg(theme.warning);
    }
}

fn render_choice_list(
    selection: &Selection,
    max_rows: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let focused = selection.selected_position();
    let (start, slice) = selection.window(max_rows.max(1));
    let mut lines = Vec::new();
    for (offset, (_, label)) in slice.into_iter().enumerate() {
        let is_focused = start + offset == focused;
        let gutter = if is_focused {
            Span::styled(
                glyphs::FOCUS_GUTTER,
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::raw(glyphs::EMPTY_GUTTER)
        };
        let style = if is_focused {
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        lines.push(Line::from(vec![gutter, Span::styled(label.to_owned(), style)]));
    }
    lines
}

fn render_edit_field(
    label: &str,
    editor: &Editor,
    focused: bool,
    width: usize,
    theme: &Theme,
) -> Line<'static> {
    let mut spans = vec![
        Span::raw(glyphs::EMPTY_GUTTER),
        Span::styled(
            format!("{label}  "),
            Style::default().fg(if focused {
                theme.text_muted
            } else {
                theme.text_faint
            }),
        ),
    ];

    if editor.is_empty() {
        if focused {
            spans.push(Span::styled(
                " ",
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::REVERSED),
            ));
        }
        let placeholder = if label == "filter" || label == "search" {
            "type to filter"
        } else {
            ""
        };
        if !placeholder.is_empty() {
            spans.push(Span::styled(
                placeholder,
                Style::default().fg(theme.text_faint),
            ));
        }
        return Line::from(spans);
    }

    let text = editor.text();
    let chars: Vec<char> = text.chars().collect();
    let cursor = editor.cursor().1.min(chars.len());
    let prefix_cols = 2 + label.len() + 2;
    let max_body = width.saturating_sub(prefix_cols + 2).max(10);
    let view_start = cursor.saturating_sub(max_body.saturating_sub(1));
    let view_end = (view_start + max_body).min(chars.len());
    let local_cursor = cursor.saturating_sub(view_start);
    let visible = &chars[view_start..view_end];

    let before: String = visible[..local_cursor.min(visible.len())].iter().collect();
    let cursor_ch = visible.get(local_cursor).copied().unwrap_or(' ');
    let after: String = if local_cursor + 1 < visible.len() {
        visible[local_cursor + 1..].iter().collect()
    } else {
        String::new()
    };

    if !before.is_empty() {
        spans.push(Span::styled(before, Style::default().fg(theme.text_strong)));
    }
    if focused {
        spans.push(Span::styled(
            cursor_ch.to_string(),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::REVERSED),
        ));
    } else if local_cursor < visible.len() {
        spans.push(Span::styled(
            cursor_ch.to_string(),
            Style::default().fg(theme.text),
        ));
    }
    if !after.is_empty() {
        spans.push(Span::styled(after, Style::default().fg(theme.text_strong)));
    }
    Line::from(spans)
}

fn merge_panes(
    left: &[Line<'static>],
    right: &[Line<'static>],
    left_width: usize,
    gap: usize,
) -> Vec<Line<'static>> {
    let rows = left.len().max(right.len());
    let mut out = Vec::with_capacity(rows);
    for idx in 0..rows {
        let mut spans = Vec::new();
        let mut left_used = 0usize;
        if let Some(left_line) = left.get(idx) {
            for span in &left_line.spans {
                left_used += display_width(span.content.as_ref());
                spans.push(span.clone());
            }
        }
        let pad = left_width.saturating_sub(left_used) + gap;
        spans.push(Span::raw(" ".repeat(pad)));
        if let Some(right_line) = right.get(idx) {
            spans.extend(right_line.spans.clone());
        }
        out.push(Line::from(spans));
    }
    out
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
        Some(ConfigEdit::ConfirmRevoke(_)) => {
            return Some((
                CalloutTone::Warning,
                None,
                "Press enter to permanently revoke this stored grant.".to_owned(),
            ));
        }
        Some(ConfigEdit::ConfirmRemoveExternal { .. }) => {
            return Some((
                CalloutTone::Warning,
                None,
                "Press enter to remove all stored settings for this external agent in the active scope."
                    .to_owned(),
            ));
        }
        Some(_) => return None,
        None => {}
    }

    if is_split
        && surface.pane == ConfigPane::Rail
        && surface.route == ConfigRoute::Hub
        && surface.filter_editor.is_empty()
    {
        return Some((
            CalloutTone::Info,
            None,
            surface.active_rail_page().summary().to_owned(),
        ));
    }

    if is_split && surface.pane == ConfigPane::Rail && surface.filter_editor.is_empty() {
        return Some((
            CalloutTone::Info,
            None,
            surface.active_rail_page().summary().to_owned(),
        ));
    }

    let selected = surface.selected_item()?;
    if selected.description.is_empty() {
        return None;
    }
    let mut body = selected.description.clone();
    if surface.route == ConfigRoute::Page(ConfigPageId::Approvals)
        && let Some(range) = &surface.snapshot.sandbox_range
        && !range.is_empty()
    {
        body.push_str(&format!(" Sandbox: {}.", range.join("; ")));
    }
    let tone = if selected.warning {
        CalloutTone::Warning
    } else {
        CalloutTone::Info
    };
    Some((tone, None, body))
}

fn build_action_hints(surface: &ConfigSurface, is_split: bool) -> Vec<KeyHint<'static>> {
    match &surface.edit {
        Some(ConfigEdit::ModelEffort(picker)) => {
            let enter_label = if picker.is_inherit_selected() {
                "inherit"
            } else {
                "select"
            };
            let mut hints = vec![KeyHint {
                key: "enter",
                label: enter_label,
            }];
            if picker.focus == ModelEffortFocus::Effort || picker.highlighted_supports_reasoning() {
                hints.push(KeyHint {
                    key: "←→",
                    label: "effort",
                });
            }
            hints.push(KeyHint {
                key: "tab",
                label: "scope",
            });
            hints.push(KeyHint {
                key: "esc",
                label: "back",
            });
            hints
        }
        Some(ConfigEdit::ConfirmRevoke(_)) | Some(ConfigEdit::ConfirmRemoveExternal { .. }) => {
            vec![
                KeyHint {
                    key: "enter",
                    label: "confirm",
                },
                KeyHint {
                    key: "esc",
                    label: "cancel",
                },
            ]
        }
        Some(_) => vec![
            KeyHint {
                key: "enter",
                label: "save",
            },
            KeyHint {
                key: "ctrl+s",
                label: "scope",
            },
            KeyHint {
                key: "esc",
                label: "back",
            },
        ],
        None => {
            if surface.pane == ConfigPane::Rail && surface.filter_editor.is_empty() {
                return vec![
                    KeyHint {
                        key: "enter",
                        label: "open",
                    },
                    KeyHint {
                        key: "esc",
                        label: "close",
                    },
                ];
            }

            let mut hints = Vec::new();
            if let Some(selected) = surface.selected_item() {
                if let Some(ConfigItemAction::ToggleAcpAgent { enabled, .. }) =
                    &selected.space_action
                {
                    hints.push(KeyHint {
                        key: "space",
                        label: if *enabled { "disable" } else { "enable" },
                    });
                    hints.push(KeyHint {
                        key: "enter",
                        label: "details",
                    });
                } else {
                    let enter_label = match &selected.action {
                        ConfigItemAction::PickModelSlot(_) => {
                            if selected.inherited {
                                "override"
                            } else {
                                "change"
                            }
                        }
                        ConfigItemAction::ToggleBool { .. }
                        | ConfigItemAction::ToggleAcpAgent { .. }
                        | ConfigItemAction::ToggleToolInList { .. } => "toggle",
                        ConfigItemAction::OpenPage(_) | ConfigItemAction::OpenExtension(_) => {
                            "open"
                        }
                        ConfigItemAction::RevokeGrant(_) => "revoke",
                        ConfigItemAction::RemoveExternalAgent { .. } => "remove",
                        ConfigItemAction::ConnectProvider
                        | ConfigItemAction::AddExternalAgent
                        | ConfigItemAction::AddCustomKey => "add",
                        ConfigItemAction::EditText { .. } | ConfigItemAction::PickChoice { .. } => {
                            "edit"
                        }
                        ConfigItemAction::InfoOnly | ConfigItemAction::SectionHeader => "",
                    };
                    if !enter_label.is_empty() {
                        hints.push(KeyHint {
                            key: "enter",
                            label: enter_label,
                        });
                    }
                }

                if selected.reset_key.is_some() {
                    let reset_label =
                        if matches!(selected.action, ConfigItemAction::PickModelSlot(_)) {
                            "inherit"
                        } else {
                            "reset"
                        };
                    hints.push(KeyHint {
                        key: "ctrl+r",
                        label: reset_label,
                    });
                }
            }

            let esc_label = match &surface.route {
                ConfigRoute::Hub => "close",
                ConfigRoute::Page(page) if surface.onboarding_entry_page == Some(*page) => "close",
                ConfigRoute::Page(_) if is_split && surface.pane == ConfigPane::Rail => "close",
                ConfigRoute::Page(_) | ConfigRoute::Extension(_) => "back",
            };
            hints.push(KeyHint {
                key: "esc",
                label: esc_label,
            });
            hints
        }
    }
}
