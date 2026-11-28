use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    flow::{SubtaskFlow, SubtaskStage},
    strings,
};
use crate::{
    login::render_inline_field,
    theme::Theme,
    ui::{
        Callout, CalloutTone, KeyHint,
        glyphs::{EMPTY_GUTTER, FOCUS_GUTTER},
        render_callout,
    },
};

pub fn action_hints(flow: &SubtaskFlow) -> Vec<KeyHint<'static>> {
    match &flow.stage {
        SubtaskStage::SelectAgent { .. } => vec![
            KeyHint {
                key: "enter",
                label: "select",
            },
            KeyHint {
                key: "esc",
                label: "close",
            },
        ],
        SubtaskStage::EnterTask { .. } => vec![
            KeyHint {
                key: "enter",
                label: "launch",
            },
            KeyHint {
                key: "esc",
                label: "back",
            },
        ],
    }
}

pub fn footer_hint(flow: &SubtaskFlow) -> String {
    action_hints(flow)
        .into_iter()
        .map(|hint| format!("{} {}", hint.key, hint.label))
        .collect::<Vec<_>>()
        .join("   ")
}

pub fn overlay_lines(
    flow: &SubtaskFlow,
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
    let mut lines = Vec::new();
    let mut input_line = None;
    match &flow.stage {
        SubtaskStage::SelectAgent { selection, agents } => {
            if !selection.filter().is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("filter: {}_", selection.filter()),
                    Style::default().fg(theme.text_strong),
                )));
                lines.push(Line::default());
            }
            let focused = selection.selected_position();
            let (start, slice) = selection.window((list_budget / 2).max(3));
            for (offset, (index, label)) in slice.into_iter().enumerate() {
                let selected = start + offset == focused;
                let enabled = agents.get(index).is_none_or(|agent| agent.enabled);
                let marker = if selected { FOCUS_GUTTER } else { EMPTY_GUTTER };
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
            lines.push(Line::default());
            lines.extend(render_callout(
                &Callout {
                    tone: CalloutTone::Info,
                    title: None,
                    body: &strings::agent_hint(),
                },
                width,
                theme,
            ));
        }
        SubtaskStage::EnterTask { agent, editor, .. } => {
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
                    body: &strings::task_hint(agent),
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
