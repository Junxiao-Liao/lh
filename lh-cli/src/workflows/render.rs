use ratatui::{
    style::Style,
    text::{Line, Span},
};

use super::{
    flow::{WorkflowFlow, WorkflowStage},
    strings,
};
use crate::{login::render_inline_field, render::selection_lines_windowed, theme::Theme};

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
) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
    let mut lines = Vec::new();
    let mut input_line = None;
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
            input_line = Some((lines.len(), 2));
            lines.push(render_inline_field("> ", editor, false, width, theme));
        }
    }
    if let Some(message) = &flow.message {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(theme.warning),
        )));
    }
    (lines, input_line)
}
