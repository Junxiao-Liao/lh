use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    flow::{SubtaskFlow, SubtaskStage},
    strings,
};
use crate::theme::Theme;

pub fn footer_hint(flow: &SubtaskFlow) -> String {
    match &flow.stage {
        SubtaskStage::SelectAgent { .. } => {
            "type filter · up/down choose · enter select · esc close".to_owned()
        }
        SubtaskStage::EnterTask { .. } => "enter launch · esc back".to_owned(),
    }
}

pub fn overlay_lines(
    flow: &SubtaskFlow,
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    match &flow.stage {
        SubtaskStage::SelectAgent { selection, agents } => {
            lines.push(Line::from(Span::styled(
                strings::agent_hint(),
                Style::default().fg(theme.text_muted),
            )));
            if !selection.filter().is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("filter: {}_", selection.filter()),
                    Style::default().fg(theme.text_strong),
                )));
            }
            lines.push(Line::default());
            let focused = selection.selected_position();
            let (start, slice) = selection.window((list_budget / 2).max(3));
            for (offset, (index, label)) in slice.into_iter().enumerate() {
                let selected = start + offset == focused;
                let enabled = agents.get(index).is_none_or(|agent| agent.enabled);
                let marker = if selected { "› " } else { "  " };
                let style = if !enabled {
                    Style::default().fg(theme.text_faint)
                } else if selected {
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme.text)
                };
                lines.push(Line::from(Span::styled(format!("{marker}{label}"), style)));
                if let Some(agent) = agents.get(index) {
                    for line in
                        crate::transcript::wrap_line(&agent.description, width.saturating_sub(4).max(12))
                    {
                        lines.push(Line::from(Span::styled(
                            format!("    {line}"),
                            Style::default().fg(theme.text_muted),
                        )));
                    }
                }
            }
        }
        SubtaskStage::EnterTask { agent, editor, .. } => {
            lines.push(Line::from(Span::styled(
                strings::task_hint(agent),
                Style::default().fg(theme.text_muted),
            )));
            lines.push(Line::default());
            let wrapped = crate::transcript::wrap_line(&editor.text(), width.saturating_sub(4).max(12));
            let last_idx = wrapped.len().saturating_sub(1);
            for (pos, line) in wrapped.into_iter().enumerate() {
                let prefix = if pos == 0 { "> " } else { "  " };
                let mut spans = vec![
                    Span::styled(prefix, Style::default().fg(theme.accent)),
                    Span::styled(line, Style::default().fg(theme.text_strong)),
                ];
                if pos == last_idx {
                    spans.push(Span::styled("_", Style::default().fg(theme.accent)));
                }
                lines.push(Line::from(spans));
            }
        }
    }
    if let Some(message) = &flow.message {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(theme.warning),
        )));
    }
    lines
}
