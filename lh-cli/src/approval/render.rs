use lh_core::ExecutionLocation;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::view::ApprovalView;
use crate::{
    theme::Theme,
    transcript::{display_width, wrap_line},
    ui::{
        Callout, CalloutTone, KeyHint,
        glyphs::{CONTENT_GUTTER, EMPTY_GUTTER},
        render_callout, render_segmented,
    },
};

pub fn action_hints() -> Vec<KeyHint<'static>> {
    vec![
        KeyHint {
            key: "←→",
            label: "choose",
        },
        KeyHint {
            key: "enter",
            label: "confirm",
        },
        KeyHint {
            key: "esc",
            label: "deny",
        },
    ]
}

pub fn render(view: &ApprovalView, width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let width = width.max(16);
    let mut lines = Vec::new();

    for wrapped in wrap_line(&view.action_line, width) {
        lines.push(Line::from(Span::styled(
            wrapped,
            Style::default()
                .fg(theme.text_strong)
                .add_modifier(Modifier::BOLD),
        )));
    }

    let loc_color = match view.location {
        ExecutionLocation::Sandbox => theme.success,
        ExecutionLocation::Host => theme.warning,
    };
    lines.push(Line::from(Span::styled(
        view.location_line.clone(),
        Style::default().fg(loc_color).add_modifier(Modifier::BOLD),
    )));

    if let Some(body) = &view.review_body {
        lines.push(Line::default());
        let gutter_style = Style::default().fg(theme.text_faint);
        let body_style = Style::default().fg(theme.text_muted);
        for raw_line in body.lines() {
            for wrapped in wrap_line(raw_line, width.saturating_sub(2).max(8)) {
                lines.push(Line::from(vec![
                    Span::styled(CONTENT_GUTTER, gutter_style),
                    Span::styled(wrapped, body_style),
                ]));
            }
        }
    }

    if !view.reason_line.trim().is_empty() {
        lines.push(Line::default());
        let tone = match view.location {
            ExecutionLocation::Host => CalloutTone::Warning,
            ExecutionLocation::Sandbox => CalloutTone::Info,
        };
        lines.extend(render_callout(
            &Callout {
                tone,
                title: None,
                body: &view.reason_line,
            },
            width,
            theme,
        ));
    }

    lines.push(Line::default());

    let visible = view.selection.visible();
    let choices: Vec<&str> = visible
        .iter()
        .map(|(_, label)| strip_choice_prefix(label))
        .collect();
    let focused = view.selection.selected_position();
    lines.extend(render_segmented_wrapped(&choices, focused, width, theme));

    lines
}

fn strip_choice_prefix(label: &str) -> &str {
    if let Some(rest) = label.strip_prefix('[')
        && let Some((digits, tail)) = rest.split_once("] ")
        && !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
    {
        return tail;
    }
    label
}

fn render_segmented_wrapped(
    options: &[&str],
    selected: usize,
    width: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let spans = render_segmented(options, selected, true, theme);
    let total_width: usize = spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    if display_width(EMPTY_GUTTER) + total_width <= width {
        let mut row = vec![Span::raw(EMPTY_GUTTER)];
        row.extend(spans);
        return vec![Line::from(row)];
    }

    let mut rows = Vec::new();
    let mut current = vec![Span::raw(EMPTY_GUTTER)];
    let mut current_w = display_width(EMPTY_GUTTER);
    let mut option_idx = 0usize;

    for (index, option) in options.iter().enumerate() {
        let seg_spans = render_segmented(&[*option], usize::from(index != selected), true, theme);
        let seg_w: usize = seg_spans
            .iter()
            .map(|span| display_width(span.content.as_ref()))
            .sum();
        let sep_w = if option_idx > 0 { 2 } else { 0 };
        if option_idx > 0 && current_w + sep_w + seg_w > width {
            rows.push(Line::from(current));
            current = vec![Span::raw(EMPTY_GUTTER)];
            current_w = display_width(EMPTY_GUTTER);
            option_idx = 0;
        }
        if option_idx > 0 {
            current.push(Span::raw("  "));
            current_w += 2;
        }
        current.extend(seg_spans);
        current_w += seg_w;
        option_idx += 1;
    }
    if !current.is_empty() {
        rows.push(Line::from(current));
    }
    rows
}
