use ratatui::{
    style::Style,
    text::{Line, Span},
};

use crate::{login::render_inline_field, render::selection_lines, theme::Theme};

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

pub fn overlay_lines(
    flow: &ResearchFlow,
    width: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
    let mut lines = Vec::new();
    let mut input_line = None;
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
