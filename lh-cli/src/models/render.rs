use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use rust_i18n::t;

use crate::{
    render::{selection_lines, selection_lines_windowed},
    theme::Theme,
};

use super::{effort::EffortPicker, picker::ModelPicker};

pub fn render_model_picker(
    picker: &ModelPicker,
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let active = picker.active_model.as_deref().unwrap_or("none");
    let providers_text = if picker.providers.is_empty() {
        "none installed".to_owned()
    } else {
        picker.providers.join(", ")
    };
    let mut lines = vec![
        Line::from(vec![
            Span::styled("active: ", Style::default().fg(theme.text_faint)),
            Span::styled(
                active.to_owned(),
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("  ·  save to: ", Style::default().fg(theme.text_faint)),
            Span::styled(
                picker.scope.as_str().to_owned(),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(vec![
            Span::styled("providers: ", Style::default().fg(theme.text_faint)),
            Span::styled(providers_text, Style::default().fg(theme.text_muted)),
        ]),
        Line::from(vec![
            Span::styled("search: ", Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)),
            Span::styled(
                format!("{}_", picker.selection.filter()),
                Style::default().fg(theme.text_strong),
            ),
        ]),
        Line::default(),
    ];

    if picker.loading {
        lines.push(Line::from(Span::styled(
            "Loading model catalogs from installed provider extensions...",
            Style::default().fg(theme.text_muted),
        )));
        return lines;
    }

    if picker.providers.is_empty() {
        lines.push(Line::from(Span::styled(
            "No provider extensions are installed.",
            Style::default()
                .fg(theme.warning)
                .add_modifier(Modifier::BOLD),
        )));
        for guidance in [
            "Run `lh install official` to install OpenRouter, OpenAI, Anthropic, Gemini & web tools,",
            "or install/create a custom provider extension under ~/.local/share/lh/extensions/ and run /reload.",
        ] {
            for wrapped in crate::transcript::wrap_line(guidance, width.max(20)) {
                lines.push(Line::from(Span::styled(
                    wrapped,
                    Style::default().fg(theme.text_muted),
                )));
            }
        }
        return lines;
    }

    if picker.models.is_empty() {
        lines.push(Line::from(Span::styled(
            "No models available from installed providers yet.",
            Style::default().fg(theme.warning),
        )));
        lines.push(Line::from(Span::styled(
            "Run /login to add a provider API key or subscription, then reopen /model.",
            Style::default().fg(theme.text_muted),
        )));
        for warning in &picker.warnings {
            for wrapped in crate::transcript::wrap_line(warning, width.max(20)) {
                lines.push(Line::from(Span::styled(
                    wrapped,
                    Style::default().fg(theme.text_faint),
                )));
            }
        }
        return lines;
    }

    if !picker.has_query() {
        lines.push(Line::from(Span::styled(
            t!("models.search_hint", count = picker.models.len()).to_string(),
            Style::default().fg(theme.text_muted),
        )));
        if !picker.warnings.is_empty() {
            lines.push(Line::default());
            for warning in picker.warnings.iter().take(3) {
                for wrapped in crate::transcript::wrap_line(warning, width.max(20)) {
                    lines.push(Line::from(Span::styled(
                        wrapped,
                        Style::default().fg(theme.text_faint),
                    )));
                }
            }
        }
        return lines;
    }

    if picker.selection.is_empty() {
        lines.push(Line::from(Span::styled(
            t!("models.no_matches", query = picker.selection.filter()).to_string(),
            Style::default().fg(theme.warning),
        )));
        return lines;
    }
    lines.extend(selection_lines_windowed(&picker.selection, list_budget, theme));
    lines
}

pub fn render_effort_picker(picker: &EffortPicker, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(Span::styled(
        t!("models.effort_hint").to_string(),
        Style::default().fg(theme.text_muted),
    ))];
    lines.push(Line::default());
    lines.extend(selection_lines(&picker.selection, theme));
    lines
}
