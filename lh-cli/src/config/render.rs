use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use super::{
    external_agent_form::ExternalAgentStep,
    pages::{ConfigPageId, ConfigRoute},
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

    lines.push(Line::from(vec![
        Span::styled(
            surface.breadcrumb(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("    save scope: ", Style::default().fg(theme.text_faint)),
        Span::styled(
            surface.target_scope.as_str().to_owned(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
    ]));

    if surface.route == ConfigRoute::Page(ConfigPageId::Approvals)
        && let Some(range) = &surface.snapshot.sandbox_range
    {
        lines.push(Line::from(Span::styled(
            t!(super::strings::SANDBOX_RANGE).to_string(),
            Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::BOLD),
        )));
        for line in range {
            lines.push(Line::from(Span::styled(
                truncate(line, width),
                Style::default().fg(theme.text_faint),
            )));
        }
    }
    lines.push(Line::default());

    match &surface.edit {
        Some(ConfigEdit::NewKey { editor }) => {
            lines.push(Line::from(Span::styled(
                t!(super::strings::NEW_KEY_PROMPT).to_string(),
                Style::default().fg(theme.text_muted),
            )));
            meta.input_line = Some((lines.len(), 2));
            lines.push(render_inline_field("> ", editor, false, width, theme));
        }
        Some(ConfigEdit::Value { key, label, editor }) => {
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
            lines.push(Line::from(Span::styled(
                format!("Remove external ACP subagent '{name}'?"),
                Style::default()
                    .fg(theme.warning)
                    .add_modifier(Modifier::BOLD),
            )));
            lines.push(Line::from(Span::styled(
                format!("  Resets subagents.external.{name}.* in {} scope.", surface.target_scope.as_str()),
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
                let effective_budget = list_budget.saturating_sub(3).max(4);
                lines.extend(selection_lines_windowed(
                    &surface.selection,
                    effective_budget,
                    theme,
                ));
            }
            if let Some(selected) = surface.selected_item()
                && !selected.description.is_empty()
            {
                lines.push(Line::default());
                for wrapped in crate::transcript::wrap_line(&selected.description, width.max(20)) {
                    lines.push(Line::from(Span::styled(
                        wrapped,
                        Style::default().fg(theme.text_muted),
                    )));
                }
            }
        }
    }

    if let Some(message) = &surface.message {
        lines.push(Line::default());
        let color = if surface.message_is_error {
            theme.error
        } else {
            theme.success
        };
        lines.push(Line::from(Span::styled(
            truncate(message, width),
            Style::default().fg(color),
        )));
    }
    (lines, meta)
}

fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    let mut result: String = text.chars().take(width.saturating_sub(1)).collect();
    result.push('…');
    result
}
