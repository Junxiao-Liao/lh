//! The `/subtask` overlay: the agent selection with descriptions, then the
//! task editor, plus a status message.

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    flow::{SubtaskFlow, SubtaskStage},
    strings,
};
use crate::theme::Theme;

pub fn overlay_lines(flow: &SubtaskFlow, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(Span::styled(
        strings::title(),
        Style::default().fg(theme.accent).add_modifier(Modifier::BOLD),
    ))];
    match &flow.stage {
        SubtaskStage::SelectAgent { selection, agents } => {
            lines.push(Line::from(Span::styled(
                strings::agent_hint(),
                Style::default().fg(theme.text_muted),
            )));
            let focused = selection.selected_position();
            for (position, (index, label)) in selection.visible().into_iter().enumerate() {
                let selected = position == focused;
                let marker = if selected { "> " } else { "  " };
                let style = if selected {
                    Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(theme.text)
                };
                lines.push(Line::from(Span::styled(format!("{marker}{label}"), style)));
                if let Some(agent) = agents.get(index) {
                    for line in crate::transcript::wrap_line(&agent.description, width.saturating_sub(4)) {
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
            let text = editor.text();
            if text.is_empty() {
                lines.push(Line::from(Span::styled("> ", Style::default().fg(theme.text))));
            } else {
                for line in text.lines() {
                    lines.push(Line::from(Span::styled(
                        format!("> {line}"),
                        Style::default().fg(theme.text),
                    )));
                }
            }
        }
    }
    if let Some(message) = &flow.message {
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(theme.warning),
        )));
    }
    lines
}