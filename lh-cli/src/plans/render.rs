use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    checklist::{entry_line, header, status_color},
    editor::PlanEditor,
};
use crate::{
    login::render_inline_field,
    theme::Theme,
    transcript::wrap_line,
    ui::{
        Callout, CalloutTone, KeyHint,
        glyphs::{EMPTY_GUTTER, FOCUS_GUTTER},
        render_callout,
    },
};

pub fn action_hints(editor: &PlanEditor) -> Vec<KeyHint<'static>> {
    if editor.edit.is_some() {
        vec![
            KeyHint {
                key: "enter",
                label: "save",
            },
            KeyHint {
                key: "esc",
                label: "cancel",
            },
        ]
    } else {
        vec![
            KeyHint {
                key: "enter",
                label: "edit",
            },
            KeyHint {
                key: "space",
                label: "status",
            },
            KeyHint {
                key: "a",
                label: "add",
            },
            KeyHint {
                key: "esc",
                label: "close",
            },
        ]
    }
}

pub fn footer_hint(editor: &PlanEditor) -> String {
    action_hints(editor)
        .into_iter()
        .map(|hint| format!("{} {}", hint.key, hint.label))
        .collect::<Vec<_>>()
        .join("   ")
}

pub fn render(
    editor: &PlanEditor,
    width: usize,
    list_budget: usize,
    theme: &Theme,
) -> (Vec<Line<'static>>, Option<(usize, usize)>) {
    let mut lines = vec![Line::from(vec![
        Span::styled(
            header(&editor.entries),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  [in system prompt]", Style::default().fg(theme.text_faint)),
    ])];
    lines.push(Line::default());
    let mut input_line = None;

    if editor.entries.is_empty() {
        lines.extend(render_callout(
            &Callout {
                tone: CalloutTone::Info,
                title: None,
                body: "No plan items yet. Press a to add an item; the plan is injected into the system prompt.",
            },
            width,
            theme,
        ));
    } else {
        let len = editor.entries.len();
        let count = len.min(list_budget.max(4));
        let start = if len <= count {
            0
        } else {
            editor.selected.saturating_sub(count / 2).min(len - count)
        };
        let end = (start + count).min(len);
        for (index, entry) in editor.entries.iter().enumerate().take(end).skip(start) {
            let focused = index == editor.selected;
            if focused
                && let Some(edit) = &editor.edit
            {
                input_line = Some((lines.len(), 2));
                lines.push(render_inline_field(
                    FOCUS_GUTTER,
                    edit,
                    false,
                    width,
                    theme,
                ));
                continue;
            }
            let marker = if focused { FOCUS_GUTTER } else { EMPTY_GUTTER };
            let style = if focused {
                Style::default()
                    .fg(status_color(entry.status, theme))
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(status_color(entry.status, theme))
            };
            for (position, wrapped) in
                wrap_line(&entry_line(entry), width.saturating_sub(2).max(8))
                    .into_iter()
                    .enumerate()
            {
                let prefix = if position == 0 { marker } else { EMPTY_GUTTER };
                lines.push(Line::from(Span::styled(format!("{prefix}{wrapped}"), style)));
            }
        }
        if len > count {
            lines.push(Line::from(Span::styled(
                format!("  showing {}-{end} of {len}", start + 1),
                Style::default().fg(theme.text_faint),
            )));
        }
    }
    if let Some(message) = &editor.message {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            message.clone(),
            Style::default().fg(theme.warning),
        )));
    }
    (lines, input_line)
}
