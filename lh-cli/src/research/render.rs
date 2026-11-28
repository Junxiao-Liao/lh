use ratatui::{
    style::Style,
    text::{Line, Span},
};

use crate::{render::selection_lines, theme::Theme};

use super::{
    flow::{ResearchFlow, ResearchStage},
    strings,
};

pub fn footer_hint(flow: &ResearchFlow) -> String {
    match &flow.stage {
        ResearchStage::SelectDepth { .. } => "up/down choose · enter select · esc close".to_owned(),
        ResearchStage::EnterQuestion { .. } => "enter start · esc back".to_owned(),
    }
}

pub fn overlay_lines(flow: &ResearchFlow, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    match &flow.stage {
        ResearchStage::SelectDepth { selection, .. } => {
            lines.push(Line::from(Span::styled(
                strings::select_depth_hint(),
                Style::default().fg(theme.text_muted),
            )));
            lines.push(Line::default());
            lines.extend(selection_lines(selection, theme));
        }
        ResearchStage::EnterQuestion { depth, editor } => {
            lines.push(Line::from(Span::styled(
                strings::question_hint(depth.as_str()),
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
