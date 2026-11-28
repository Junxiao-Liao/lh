use ratatui::{
    style::Style,
    text::{Line, Span},
};

use super::{
    flow::{WorkflowFlow, WorkflowStage},
    strings,
};
use crate::{render::selection_lines_windowed, theme::Theme};

pub fn footer_hint(flow: &WorkflowFlow) -> String {
    match &flow.stage {
        WorkflowStage::SelectWorkflow { .. } => {
            "type filter · up/down choose · enter select · esc close".to_owned()
        }
        WorkflowStage::EnterArguments { .. } => "enter run · esc back".to_owned(),
    }
}

pub fn overlay_lines(
    flow: &WorkflowFlow,
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    match &flow.stage {
        WorkflowStage::SelectWorkflow { selection, .. } => {
            if selection.total_len() == 0 {
                lines.push(Line::from(Span::styled(
                    strings::empty_message(),
                    Style::default().fg(theme.text_muted),
                )));
            } else {
                lines.push(Line::from(Span::styled(
                    strings::select_hint(),
                    Style::default().fg(theme.text_muted),
                )));
                if !selection.filter().is_empty() {
                    lines.push(Line::from(Span::styled(
                        format!("filter: {}_", selection.filter()),
                        Style::default().fg(theme.text_strong),
                    )));
                }
                lines.push(Line::default());
                lines.extend(selection_lines_windowed(selection, list_budget, theme));
            }
        }
        WorkflowStage::EnterArguments { file, editor } => {
            lines.push(Line::from(Span::styled(
                strings::args_hint(&file.name),
                Style::default().fg(theme.text_muted),
            )));
            lines.push(Line::default());
            let wrapped =
                crate::transcript::wrap_line(&editor.text(), width.saturating_sub(4).max(12));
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
