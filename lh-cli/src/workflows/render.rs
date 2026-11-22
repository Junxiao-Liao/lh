//! The `/workflow` overlay: the discovered-workflow selection, then the
//! free-form arguments editor.

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    flow::{WorkflowFlow, WorkflowStage},
    strings,
};
use crate::theme::Theme;

pub fn overlay_lines(flow: &WorkflowFlow, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(Span::styled(
        strings::title(),
        Style::default().fg(theme.accent).add_modifier(Modifier::BOLD),
    ))];
    match &flow.stage {
        WorkflowStage::SelectWorkflow { selection, .. } => {
            if selection.is_empty() {
                lines.push(Line::from(Span::styled(
                    strings::empty_message(),
                    Style::default().fg(theme.text_muted),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    strings::select_hint(),
                    Style::default().fg(theme.text_muted),
                )));
                let focused = selection.selected_position();
                for (position, (_, label)) in selection.visible().into_iter().enumerate() {
                    let selected = position == focused;
                    let marker = if selected { "> " } else { "  " };
                    let style = if selected {
                        Style::default().fg(theme.accent).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(theme.text)
                    };
                    lines.push(Line::from(Span::styled(format!("{marker}{label}"), style)));
                }
            }
        }
        WorkflowStage::EnterArguments { file, editor } => {
            lines.push(Line::from(Span::styled(
                strings::args_hint(&file.name),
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
    let _ = width;
    lines
}