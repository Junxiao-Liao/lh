use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::steps::{OnboardingFlow, OnboardingStep, StepStatus};
use crate::{models::effort_label, theme::Theme};

pub struct OnboardingStatus<'a> {
    pub connected_providers: Vec<&'a str>,
    pub available_providers: Vec<&'a str>,
    pub active_model: &'a str,
    pub thinking: f64,
    pub permission_mode: &'a str,
    pub reviewer_model: Option<&'a str>,
    pub edit_mode: &'a str,
    pub edit_apply_model: Option<&'a str>,
    pub subagent_runner: &'a str,
    pub installed_extensions: &'a [String],
}

pub fn footer_hint(flow: &OnboardingFlow) -> String {
    if flow.current == OnboardingStep::Extensions && flow.finished_last_step {
        "enter start chatting · backspace/left back · esc close".to_owned()
    } else if flow.current.prev().is_some() {
        "enter configure · tab/s skip · backspace/left back · esc start chatting".to_owned()
    } else {
        "enter configure · tab/s skip · esc start chatting".to_owned()
    }
}

pub fn render(
    flow: &OnboardingFlow,
    status: &OnboardingStatus<'_>,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    lines.extend(render_step_rail(flow, width, theme));
    lines.push(Line::from(Span::styled(
        "─".repeat(width.max(12)),
        Style::default().fg(theme.border),
    )));
    lines.push(Line::default());

    let step = flow.current;
    let badge_text = if step == OnboardingStep::Extensions && flow.finished_last_step {
        "[done]"
    } else if step.is_required() {
        "[required]"
    } else {
        "[optional]"
    };
    let badge_style = if step == OnboardingStep::Extensions && flow.finished_last_step {
        Style::default().fg(theme.success)
    } else if step.is_required() {
        Style::default().fg(theme.warning)
    } else {
        Style::default().fg(theme.text_faint)
    };

    lines.push(Line::from(vec![
        Span::styled(
            format!("Step {}: {}", step.number(), step.title()),
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(badge_text, badge_style),
    ]));

    for wrapped in crate::transcript::wrap_line(step.description(), width.max(20)) {
        lines.push(Line::from(Span::styled(
            wrapped,
            Style::default().fg(theme.text_muted),
        )));
    }
    lines.push(Line::default());

    for (label, value, is_highlight) in status_rows(step, status) {
        let value_style = if is_highlight {
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text_muted)
        };
        lines.push(Line::from(vec![
            Span::styled("│ ", Style::default().fg(theme.accent)),
            Span::styled(
                format!("{label:<14}"),
                Style::default().fg(theme.text_faint),
            ),
            Span::styled(truncate(&value, width.saturating_sub(18)), value_style),
        ]));
    }

    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        "─".repeat(width.max(12)),
        Style::default().fg(theme.border),
    )));

    let primary_label = if step == OnboardingStep::Extensions && flow.finished_last_step {
        "finish and start chatting".to_owned()
    } else {
        format!("configure {}", step.label().to_ascii_lowercase())
    };
    lines.push(Line::from(vec![
        Span::styled(
            "Enter",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" {primary_label}"), Style::default().fg(theme.text)),
        Span::styled("   ·   ", Style::default().fg(theme.text_faint)),
        Span::styled("Tab / s", Style::default().fg(theme.text_strong)),
        Span::styled(" skip/next", Style::default().fg(theme.text_muted)),
    ]));

    let mut secondary = Vec::new();
    if step.prev().is_some() {
        secondary.push(Span::styled(
            "Backspace / Left",
            Style::default().fg(theme.text_strong),
        ));
        secondary.push(Span::styled(" back", Style::default().fg(theme.text_muted)));
        secondary.push(Span::styled("   ·   ", Style::default().fg(theme.text_faint)));
    }
    secondary.push(Span::styled("Esc", Style::default().fg(theme.text_strong)));
    secondary.push(Span::styled(
        " start chatting now",
        Style::default().fg(theme.text_muted),
    ));
    lines.push(Line::from(secondary));

    lines
}

fn render_step_rail(flow: &OnboardingFlow, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut current_spans: Vec<Span<'static>> = Vec::new();
    let mut current_len = 0usize;
    let connector = " ─ ";
    let connector_len = 3usize;
    let max_width = width.max(20);

    for step in OnboardingStep::ALL {
        let status = flow.status_of(*step);
        let icon = match status {
            StepStatus::Done => "✓ ",
            StepStatus::Current => "● ",
            StepStatus::Upcoming => "○ ",
            StepStatus::Skipped => "– ",
        };
        let label = format!("{} {}", step.number(), step.label());
        let item_len = 2 + label.chars().count();
        let needed = if current_spans.is_empty() {
            item_len
        } else {
            connector_len + item_len
        };

        if !current_spans.is_empty() && current_len + needed > max_width {
            lines.push(Line::from(current_spans));
            current_spans = Vec::new();
            current_len = 0;
        }

        if !current_spans.is_empty() {
            current_spans.push(Span::styled(connector, Style::default().fg(theme.border)));
            current_len += connector_len;
        }

        let icon_style = match status {
            StepStatus::Done => Style::default()
                .fg(theme.success)
                .add_modifier(Modifier::BOLD),
            StepStatus::Current => Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
            StepStatus::Upcoming | StepStatus::Skipped => Style::default().fg(theme.text_faint),
        };
        let text_style = match status {
            StepStatus::Done => Style::default().fg(theme.text_strong),
            StepStatus::Current => Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
            StepStatus::Upcoming | StepStatus::Skipped => Style::default().fg(theme.text_faint),
        };

        current_spans.push(Span::styled(icon, icon_style));
        current_spans.push(Span::styled(label, text_style));
        current_len += item_len;
    }

    if !current_spans.is_empty() {
        lines.push(Line::from(current_spans));
    }
    lines
}

fn status_rows(step: OnboardingStep, status: &OnboardingStatus<'_>) -> Vec<(&'static str, String, bool)> {
    let connected = if status.connected_providers.is_empty() {
        "none connected yet".to_owned()
    } else {
        status.connected_providers.join(", ")
    };
    let model_text = if status.active_model.is_empty() || status.active_model == "no model" {
        "(unset)".to_owned()
    } else {
        status.active_model.to_owned()
    };
    let effort_text = format!(
        "{} ({})",
        crate::models::format_effort(status.thinking),
        effort_label(status.thinking)
    );

    match step {
        OnboardingStep::Provider => {
            let available = if status.available_providers.is_empty() {
                "none installed".to_owned()
            } else {
                status.available_providers.join(", ")
            };
            vec![
                ("connected", connected, !status.connected_providers.is_empty()),
                ("available", available, false),
            ]
        }
        OnboardingStep::Model => {
            vec![
                ("active model", model_text, status.active_model != "no model"),
                ("effort", effort_text, false),
                ("providers", connected, false),
            ]
        }
        OnboardingStep::Permissions => {
            let reviewer = status.reviewer_model.unwrap_or("(unset)").to_owned();
            vec![
                ("mode", status.permission_mode.to_owned(), true),
                ("reviewer", reviewer, false),
            ]
        }
        OnboardingStep::Editing => {
            let mut rows = vec![("edit mode", status.edit_mode.to_owned(), true)];
            if status.edit_mode == "lazy" {
                rows.push((
                    "apply model",
                    status.edit_apply_model.unwrap_or("(active model)").to_owned(),
                    false,
                ));
            }
            rows
        }
        OnboardingStep::Subagents => {
            let runner = if status.subagent_runner.is_empty() || status.subagent_runner == "lh" {
                "lh (built-in)".to_owned()
            } else {
                status.subagent_runner.to_owned()
            };
            vec![
                ("runner", runner, true),
                ("active model", model_text, false),
            ]
        }
        OnboardingStep::Extensions => {
            let ext_text = if status.installed_extensions.is_empty() {
                "none installed".to_owned()
            } else {
                format!(
                    "{} installed ({})",
                    status.installed_extensions.len(),
                    status.installed_extensions.join(", ")
                )
            };
            vec![
                ("extensions", ext_text, !status.installed_extensions.is_empty()),
                ("model", format!("{model_text} · {effort_text}"), false),
            ]
        }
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
