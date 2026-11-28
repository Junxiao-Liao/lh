use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    external_agent_form::ExternalAgentStep,
    pages::{ConfigItemAction, ConfigPageId, ConfigRoute},
    strings::EMPTY,
    surface::{ConfigEdit, ConfigSurface},
};
use crate::{
    login::render_inline_field,
    models::{SliderRenderMeta, render_effort_slider},
    render::selection_lines_windowed,
    theme::Theme,
};

pub struct ConfigRenderMeta {
    pub input_line: Option<(usize, usize)>,
    pub slider: Option<SliderRenderMeta>,
}

pub fn footer_hint(surface: &ConfigSurface) -> String {
    match &surface.edit {
        Some(ConfigEdit::NewKey { .. }) | Some(ConfigEdit::Value { .. }) => {
            format!(
                "enter save ({}) · ctrl+s switch scope · esc back",
                surface.target_scope.as_str()
            )
        }
        Some(ConfigEdit::Choice { .. }) => {
            format!(
                "type filter · up/down choose · enter save ({}) · ctrl+s scope · esc back",
                surface.target_scope.as_str()
            )
        }
        Some(ConfigEdit::Effort { .. }) => {
            format!(
                "left/right or drag bar or type 0..1 · enter save ({}) · ctrl+s scope · esc back",
                surface.target_scope.as_str()
            )
        }
        Some(ConfigEdit::ExternalAgent(_)) => {
            format!(
                "type value · enter next/save ({}) · ctrl+s scope · esc back",
                surface.target_scope.as_str()
            )
        }
        Some(ConfigEdit::ConfirmRevoke(_)) => "enter confirm revoke · esc cancel".to_owned(),
        Some(ConfigEdit::ConfirmRemoveExternal { .. }) => {
            format!(
                "enter confirm remove ({}) · esc cancel",
                surface.target_scope.as_str()
            )
        }
        None => match &surface.route {
            ConfigRoute::Hub => format!(
                "type to search all settings · enter open · ctrl+s scope [{}] · esc close",
                surface.target_scope.as_str()
            ),
            ConfigRoute::Page(page) if surface.onboarding_entry_page == Some(*page) => format!(
                "type filter · enter edit/toggle · ctrl+r reset · ctrl+s scope [{}] · esc continue setup",
                surface.target_scope.as_str()
            ),
            ConfigRoute::Page(_) | ConfigRoute::Extension(_) => format!(
                "type filter · enter edit/toggle · ctrl+r reset · ctrl+s scope [{}] · esc back",
                surface.target_scope.as_str()
            ),
        },
    }
}

pub fn render(
    surface: &ConfigSurface,
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, ConfigRenderMeta) {
    let mut lines = Vec::new();
    let mut meta = ConfigRenderMeta {
        input_line: None,
        slider: None,
    };

    lines.push(render_top_bar(surface, width, theme));
    lines.push(hairline(width, theme));

    match &surface.edit {
        Some(ConfigEdit::NewKey { editor }) => {
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(
                t!(super::strings::NEW_KEY_PROMPT).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            meta.input_line = Some((lines.len(), 2));
            lines.push(render_inline_field("> ", editor, false, width, theme));
        }
        Some(ConfigEdit::Value { key, label, editor }) => {
            lines.push(Line::default());
            lines.push(Line::from(vec![
                Span::styled(
                    label.clone(),
                    Style::default()
                        .fg(theme.text_strong)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!(" ({key})"), Style::default().fg(theme.text_faint)),
            ]));
            meta.input_line = Some((lines.len(), 2));
            lines.push(render_inline_field("> ", editor, false, width, theme));
        }
        Some(ConfigEdit::Choice {
            key,
            label,
            selection,
            filter_editor,
        }) => {
            lines.push(Line::default());
            lines.push(Line::from(vec![
                Span::styled(
                    label.clone(),
                    Style::default()
                        .fg(theme.text_strong)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!(" ({key})"), Style::default().fg(theme.text_faint)),
            ]));
            meta.input_line = Some((lines.len(), 8));
            lines.push(render_inline_field(
                "filter: ",
                filter_editor,
                false,
                width,
                theme,
            ));
            lines.push(Line::default());
            lines.extend(selection_lines_windowed(selection, list_budget, theme));
        }
        Some(ConfigEdit::Effort { key, label, slider }) => {
            lines.push(Line::default());
            lines.push(Line::from(vec![
                Span::styled(
                    label.clone(),
                    Style::default()
                        .fg(theme.text_strong)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!(" ({key})"), Style::default().fg(theme.text_faint)),
            ]));
            let base_line = lines.len();
            let (slider_lines, mut slider_meta) = render_effort_slider(slider, None, width, theme);
            slider_meta.track_line += base_line;
            slider_meta.input_line += base_line;
            meta.input_line = Some((slider_meta.input_line, slider_meta.input_col_offset));
            meta.slider = Some(slider_meta);
            lines.extend(slider_lines);
        }
        Some(ConfigEdit::ExternalAgent(form)) => {
            lines.push(Line::default());
            let step_num = match form.step {
                ExternalAgentStep::Name => 1,
                ExternalAgentStep::Command => 2,
                ExternalAgentStep::Args => 3,
                ExternalAgentStep::Env => 4,
                ExternalAgentStep::Description => 5,
            };
            lines.push(Line::from(Span::styled(
                format!("Add external ACP subagent (step {step_num}/5)"),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            )));
            lines.push(Line::default());
            let prompt = match form.step {
                ExternalAgentStep::Name => "Short harness name (for example claude or codex):",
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
                    "Optional description shown to the parent model (Enter saves):"
                }
            };
            lines.push(Line::from(Span::styled(
                prompt,
                Style::default().fg(theme.text_muted),
            )));
            meta.input_line = Some((lines.len(), 2));
            lines.push(render_inline_field(
                "> ",
                form.active_editor(),
                false,
                width,
                theme,
            ));
            if let Some(error) = &form.error {
                lines.push(Line::default());
                lines.push(Line::from(Span::styled(
                    error.clone(),
                    Style::default().fg(theme.error),
                )));
            }
        }
        Some(ConfigEdit::ConfirmRevoke(entry)) => {
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(
                "Revoke this grant?",
                Style::default()
                    .fg(theme.warning)
                    .add_modifier(Modifier::BOLD),
            )));
            lines.push(Line::from(Span::styled(
                format!(
                    "  [{}] {}",
                    super::grants::scope_label(entry.scope),
                    entry.label
                ),
                Style::default().fg(theme.text_strong),
            )));
        }
        Some(ConfigEdit::ConfirmRemoveExternal { name }) => {
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(
                format!("Remove external ACP subagent '{name}'?"),
                Style::default()
                    .fg(theme.warning)
                    .add_modifier(Modifier::BOLD),
            )));
            lines.push(Line::from(Span::styled(
                format!(
                    "  Resets subagents.external.{name}.* in {} scope.",
                    surface.target_scope.as_str()
                ),
                Style::default().fg(theme.text_muted),
            )));
        }
        None => {
            let prefix = if surface.route == ConfigRoute::Hub {
                "search: "
            } else {
                "filter: "
            };
            meta.input_line = Some((lines.len(), prefix.len()));
            lines.push(render_inline_field(
                prefix,
                &surface.filter_editor,
                false,
                width,
                theme,
            ));
            lines.push(Line::default());
            if surface.selection.is_empty() {
                lines.push(Line::from(Span::styled(
                    t!(EMPTY).to_string(),
                    Style::default().fg(theme.text_faint),
                )));
            } else {
                let effective_budget = list_budget.saturating_sub(4).max(4);
                lines.extend(render_two_column_list(
                    surface,
                    width,
                    effective_budget,
                    theme,
                ));
            }
            let has_detail = surface
                .selected_item()
                .is_some_and(|item| !item.description.is_empty());
            let has_sandbox_notice = surface.route == ConfigRoute::Page(ConfigPageId::Approvals)
                && surface.snapshot.sandbox_range.is_some();
            if has_detail || has_sandbox_notice {
                lines.push(Line::default());
                lines.push(hairline(width, theme));
            }
            if let Some(selected) = surface.selected_item()
                && !selected.description.is_empty()
            {
                lines.push(Line::from(vec![
                    Span::styled("│ ", Style::default().fg(theme.accent)),
                    Span::styled(
                        truncate(&selected.label, width.saturating_sub(2)),
                        Style::default()
                            .fg(theme.text_strong)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]));
                for wrapped in
                    crate::transcript::wrap_line(&selected.description, width.saturating_sub(2).max(16))
                {
                    lines.push(Line::from(vec![
                        Span::styled("│ ", Style::default().fg(theme.accent)),
                        Span::styled(wrapped, Style::default().fg(theme.text_muted)),
                    ]));
                }
            }
            if surface.route == ConfigRoute::Page(ConfigPageId::Approvals)
                && let Some(range) = &surface.snapshot.sandbox_range
            {
                if has_detail {
                    lines.push(Line::default());
                }
                lines.push(Line::from(vec![
                    Span::styled("│ ", Style::default().fg(theme.border_focus)),
                    Span::styled(
                        t!(super::strings::SANDBOX_RANGE).to_string(),
                        Style::default()
                            .fg(theme.text_muted)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]));
                for line in range {
                    lines.push(Line::from(vec![
                        Span::styled("│ ", Style::default().fg(theme.border_focus)),
                        Span::styled(
                            truncate(&format!("  {line}"), width.saturating_sub(2)),
                            Style::default().fg(theme.text_faint),
                        ),
                    ]));
                }
            }
        }
    }

    if let Some(message) = &surface.message {
        lines.push(Line::default());
        let (color, marker) = if surface.message_is_error {
            (theme.error, "✗ ")
        } else {
            (theme.success, "✓ ")
        };
        lines.push(Line::from(vec![
            Span::styled("│ ", Style::default().fg(color)),
            Span::styled(
                truncate(&format!("{marker}{message}"), width.saturating_sub(2)),
                Style::default().fg(color),
            ),
        ]));
    }
    (lines, meta)
}

fn render_top_bar(surface: &ConfigSurface, width: usize, theme: &Theme) -> Line<'static> {
    let breadcrumb = surface.breadcrumb();
    let scope_pill = format!("[{}]", surface.target_scope.as_str());
    let left_len = breadcrumb.chars().count();
    let right_len = scope_pill.chars().count();
    let gap = width
        .saturating_sub(left_len + right_len)
        .max(2);
    let left = truncate(&breadcrumb, width.saturating_sub(right_len + 2));
    Line::from(vec![
        Span::styled(
            left,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" ".repeat(gap)),
        Span::styled(
            scope_pill,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
    ])
}

fn hairline(width: usize, theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(
        "─".repeat(width.max(12)),
        Style::default().fg(theme.border),
    ))
}

fn render_two_column_list(
    surface: &ConfigSurface,
    width: usize,
    max_rows: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let visible = surface.selection.visible();
    let focused_pos = surface.selection.selected_position();
    let max_label = visible
        .iter()
        .filter_map(|(idx, _)| surface.items.get(*idx))
        .filter(|item| !item.is_section_header())
        .map(|item| item.label.chars().count())
        .max()
        .unwrap_or(16);
    let label_col = max_label.clamp(16, (width / 2).max(20));

    let mut rendered: Vec<Line<'static>> = Vec::new();
    let mut focused_line = 0usize;
    let mut is_first_row = true;

    for (pos, (idx, _)) in visible.iter().enumerate() {
        let Some(item) = surface.items.get(*idx) else {
            continue;
        };
        if item.is_section_header() {
            if !is_first_row {
                rendered.push(Line::default());
            }
            rendered.push(Line::from(Span::styled(
                format!("  {}", item.label),
                Style::default()
                    .fg(theme.text_muted)
                    .add_modifier(Modifier::BOLD),
            )));
            is_first_row = false;
            continue;
        }
        is_first_row = false;
        let is_focused = pos == focused_pos;
        if is_focused {
            focused_line = rendered.len();
        }
        let marker = if is_focused { "› " } else { "  " };
        let label_text = pad_right(&truncate(&item.label, label_col), label_col);
        let value_budget = width.saturating_sub(2 + label_col + 2);
        let scope_tag = item
            .source
            .map(|s| format!(" ({})", s.as_str()))
            .unwrap_or_default();
        let value_display = truncate(
            &item.value,
            value_budget.saturating_sub(scope_tag.chars().count()),
        );

        let marker_style = if is_focused {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        let label_style = if is_focused {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else if matches!(item.action, ConfigItemAction::InfoOnly) {
            Style::default().fg(theme.text_muted)
        } else {
            Style::default().fg(theme.text)
        };
        let value_style = if is_focused {
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD)
        } else if matches!(
            item.value.as_str(),
            "(unset)" | "none" | "off" | "none found" | "none installed"
        ) {
            Style::default().fg(theme.text_faint)
        } else {
            Style::default().fg(theme.text_muted)
        };

        let mut spans = vec![
            Span::styled(marker, marker_style),
            Span::styled(label_text, label_style),
        ];
        if !value_display.is_empty() {
            spans.push(Span::raw("  "));
            spans.push(Span::styled(value_display, value_style));
        }
        if !scope_tag.is_empty() {
            spans.push(Span::styled(scope_tag, Style::default().fg(theme.text_faint)));
        }
        rendered.push(Line::from(spans));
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
        format!("  showing lines {}-{end} of {total_lines}", start + 1),
        Style::default().fg(theme.text_faint),
    )));
    window
}

fn pad_right(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_owned()
    } else {
        format!("{text}{}", " ".repeat(width - len))
    }
}

fn truncate(text: &str, width: usize) -> String {
    if width == 0 || text.chars().count() <= width {
        return text.to_owned();
    }
    let mut result: String = text.chars().take(width.saturating_sub(1)).collect();
    result.push('…');
    result
}
