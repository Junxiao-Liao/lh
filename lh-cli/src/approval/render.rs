use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::view::ApprovalView;

type ChoiceHit = (usize, u16, u16, usize);
type ChoiceRender = (Vec<Line<'static>>, Vec<ChoiceHit>);
use crate::{
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{KeyHint, PanelTone, box_lines},
};

pub fn action_hints(scrollable: bool) -> Vec<KeyHint<'static>> {
    let mut hints = vec![
        KeyHint {
            key: "←→",
            label: "choose",
        },
        KeyHint {
            key: "1-N",
            label: "quick",
        },
        KeyHint {
            key: "enter",
            label: "confirm",
        },
        KeyHint {
            key: "esc",
            label: "deny",
        },
    ];
    if scrollable {
        hints.insert(0, KeyHint {
            key: "↑↓",
            label: "scroll",
        });
    }
    hints
}

pub fn render_scrollable_panels(
    view: &ApprovalView,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let width = width.max(4);
    let inner = width.saturating_sub(4).max(1);
    let mut lines = Vec::new();
    let mut action_lines = Vec::new();
    for wrapped in wrap_line(&view.action_line, inner) {
        action_lines.push(Line::from(Span::styled(
            wrapped,
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        )));
    }
    if let Some(directory) = &view.working_directory {
        for wrapped in wrap_line(&format!("cwd: {directory}"), inner) {
            action_lines.push(Line::from(Span::styled(
                wrapped,
                Style::default().fg(theme.text_muted),
            )));
        }
    }
    lines.extend(box_lines(
        Some(view.action_panel_title),
        None,
        action_lines,
        width,
        false,
        PanelTone::Default,
        theme,
    ));

    if let Some(body) = &view.review_body {
        lines.push(Line::default());
        let body_lines = body
            .lines()
            .flat_map(|line| wrap_line(line, inner))
            .map(|wrapped| {
                Line::from(Span::styled(
                    wrapped,
                    Style::default().fg(theme.text_muted),
                ))
            })
            .collect();
        lines.extend(box_lines(
            view.review_panel_title,
            None,
            body_lines,
            width,
            false,
            PanelTone::Default,
            theme,
        ));
    }

    lines.push(Line::default());
    let tone = match view.location {
        lh_core::ExecutionLocation::Sandbox => PanelTone::Success,
        lh_core::ExecutionLocation::Host => PanelTone::Warning,
    };
    let reason_lines = wrap_line(&view.reason_line, inner)
        .into_iter()
        .map(|wrapped| Line::from(Span::styled(wrapped, Style::default().fg(theme.text_muted))))
        .collect();
    lines.extend(box_lines(
        Some(&view.location_line),
        None,
        reason_lines,
        width,
        false,
        tone,
        theme,
    ));
    lines
}

pub fn render_pinned_choices(
    view: &ApprovalView,
    width: usize,
    theme: &Theme,
) -> ChoiceRender {
    let width = width.max(10);
    let mut rows = Vec::new();
    let mut hits = Vec::new();
    let mut current = Vec::new();
    let mut used = 0usize;
    let mut row = 0usize;
    for (index, (_, label)) in view.selection.visible().into_iter().enumerate() {
        let focused = index == view.selection.selected_position();
        let text = format!(" {label} ");
        let item_width = display_width(&text);
        if used > 0 && used + 1 + item_width > width {
            rows.push(Line::from(current));
            current = Vec::new();
            used = 0;
            row += 1;
        }
        if used > 0 {
            current.push(Span::raw(" "));
            used += 1;
        }
        let start = used;
        if focused {
            current.push(Span::styled(
                text,
                Style::default()
                    .fg(theme.pill_active_fg)
                    .bg(theme.pill_active_bg)
                    .add_modifier(Modifier::BOLD),
            ));
        } else if let Some(split) = label.find(']').map(|index| index + 1) {
            current.push(Span::styled(
                format!(" {}", &label[..split]),
                Style::default().fg(theme.border),
            ));
            current.push(Span::styled(
                format!("{} ", &label[split..]),
                Style::default().fg(theme.text_muted),
            ));
        } else {
            current.push(Span::styled(text, Style::default().fg(theme.text_muted)));
        }
        used += item_width;
        hits.push((row, start as u16, used as u16, index));
    }
    if !current.is_empty() {
        rows.push(Line::from(current));
    }
    (rows, hits)
}
