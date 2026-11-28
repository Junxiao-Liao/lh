use ratatui::{
    style::Style,
    text::{Line, Span},
};

use super::{
    flow::{WorkflowFlow, WorkflowStage},
    strings,
};
use crate::{
    login::render_inline_field,
    render::selection_lines_windowed,
    theme::Theme,
    ui::{Callout, CalloutTone, KeyHint, glyphs::FOCUS_GUTTER, render_callout},
};

pub fn action_hints(flow: &WorkflowFlow) -> Vec<KeyHint<'static>> {
    match &flow.stage {
        WorkflowStage::SelectWorkflow { .. } => vec![
            KeyHint {
                key: "enter",
                label: "select",
            },
            KeyHint {
                key: "esc",
                label: "close",
            },
        ],
        WorkflowStage::EnterArguments { .. } => vec![
            KeyHint {
                key: "enter",
                label: "run",
            },
            KeyHint {
                key: "esc",
                label: "back",
            },
        ],
    }
}

pub fn footer_hint(flow: &WorkflowFlow) -> String {
    action_hints(flow)
        .into_iter()
        .map(|hint| format!("{} {}", hint.key, hint.label))
        .collect::<Vec<_>>()
        .join("   ")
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
                lines.extend(render_callout(
                    &Callout {
                        tone: CalloutTone::Info,
                        title: None,
                        body: &strings::empty_message(),
                    },
                    width,
                    theme,
                ));
            } else {
                if !selection.filter().is_empty() {
                    lines.push(Line::from(Span::styled(
                        format!("filter: {}_", selection.filter()),
                        Style::default().fg(theme.text_strong),
                    )));
                    lines.push(Line::default());
                }
                lines.extend(selection_lines_windowed(selection, list_budget, theme));
                lines.push(Line::default());
                lines.extend(render_callout(
                    &Callout {
                        tone: CalloutTone::Info,
                        title: None,
                        body: &strings::select_hint(),
                    },
                    width,
                    theme,
                ));
            }
        }
        WorkflowStage::EnterArguments { file, editor } => {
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
                    body: &strings::args_hint(&file.name),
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
