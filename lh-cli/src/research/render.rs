use ratatui::{
    style::Style,
    text::{Line, Span},
};

use super::{
    flow::{ResearchFlow, ResearchStage},
    strings,
};
use crate::{
    login::render_inline_field,
    render::selection_lines,
    theme::Theme,
    ui::{Callout, CalloutTone, KeyHint, glyphs::FOCUS_GUTTER, render_callout},
};

pub fn action_hints(flow: &ResearchFlow) -> Vec<KeyHint<'static>> {
    match &flow.stage {
        ResearchStage::SelectDepth { .. } => vec![
            KeyHint {
                key: "enter",
                label: "select",
            },
            KeyHint {
                key: "esc",
                label: "close",
            },
        ],
        ResearchStage::EnterQuestion { .. } => vec![
            KeyHint {
                key: "enter",
                label: "start",
            },
            KeyHint {
                key: "esc",
                label: "back",
            },
        ],
    }
}

pub fn footer_hint(flow: &ResearchFlow) -> String {
    action_hints(flow)
        .into_iter()
        .map(|hint| format!("{} {}", hint.key, hint.label))
        .collect::<Vec<_>>()
        .join("   ")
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
            lines.extend(selection_lines(selection, theme));
            lines.push(Line::default());
            lines.extend(render_callout(
                &Callout {
                    tone: CalloutTone::Info,
                    title: None,
                    body: &strings::select_depth_hint(),
                },
                width,
                theme,
            ));
        }
        ResearchStage::EnterQuestion { depth, editor } => {
            input_line = Some((lines.len(), 2));
            lines.push(render_inline_field(
                FOCUS_GUTTER,
                editor,
                false,
                width,
                theme,
            ));
            lines.push(Line::default());
            lines.extend(render_callout(
                &Callout {
                    tone: CalloutTone::Info,
                    title: None,
                    body: &strings::question_hint(depth.as_str()),
                },
                width,
                theme,
            ));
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
