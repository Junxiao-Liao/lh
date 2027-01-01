use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};

use crate::{
    theme::Theme,
    transcript::{rendered_line::RenderedLine, strings::ULTRACODE_BADGE},
    ui::{
        glyphs::{FOCUS_GUTTER, HAIRLINE},
        text::{display_width, wrap_with_joins},
    },
};

pub(super) fn render_user_block(
    text: &str,
    ultracode: bool,
    follows_another_block: bool,
    width: usize,
    theme: &Theme,
) -> Vec<RenderedLine> {
    let mut lines = Vec::new();
    if follows_another_block {
        lines.push(RenderedLine::plain(
            Line::from(Span::styled(
                HAIRLINE.repeat(width),
                Style::default().fg(theme.border),
            )),
            String::new(),
            0,
            None,
        ));
    }
    let avail = width.saturating_sub(2).max(8);
    let compact = crate::skills::compact_invocation(text);
    let display = compact
        .as_ref()
        .map_or(text, |(compact, _)| compact.as_str());
    let mut pending_badges: Vec<(String, Color)> = Vec::new();
    if let Some((_, name)) = compact.as_ref() {
        pending_badges.push((
            rust_i18n::t!(crate::skills::strings::BADGE, name = name).to_string(),
            theme.text_faint,
        ));
    }
    if ultracode {
        pending_badges.push((
            rust_i18n::t!(ULTRACODE_BADGE).to_string(),
            theme.accent_secondary,
        ));
    }
    let user_bg = theme.surface_raised;
    for (index, (segment, join)) in wrap_with_joins(display, avail).into_iter().enumerate() {
        let prefix = if index == 0 { FOCUS_GUTTER } else { "  " };
        let mut spans = vec![
            Span::styled(
                prefix,
                Style::default()
                    .fg(theme.accent)
                    .bg(user_bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                segment.clone(),
                Style::default()
                    .fg(theme.text_strong)
                    .bg(user_bg)
                    .add_modifier(Modifier::BOLD),
            ),
        ];
        if index == 0 && !pending_badges.is_empty() {
            let mut used_in_row = display_width(&segment);
            let mut placed = 0;
            for (label, color) in &pending_badges {
                let inline = format!("  {label}");
                let inline_width = display_width(&inline);
                if used_in_row + inline_width <= avail {
                    spans.push(Span::styled(
                        inline,
                        Style::default().fg(*color).bg(user_bg),
                    ));
                    used_in_row += inline_width;
                    placed += 1;
                } else {
                    break;
                }
            }
            pending_badges.drain(..placed);
        }
        pad_user_row(&mut spans, width, user_bg);
        lines.push(RenderedLine::plain(Line::from(spans), segment, 2, join));
    }
    if !pending_badges.is_empty() {
        lines.push(render_overflow_badges(pending_badges, width, user_bg));
    }
    lines.push(RenderedLine::empty());
    lines
}

fn pad_user_row(spans: &mut Vec<Span<'static>>, width: usize, user_bg: Color) {
    let used: usize = spans
        .iter()
        .map(|span| display_width(span.content.as_ref()))
        .sum();
    if used < width {
        spans.push(Span::styled(
            " ".repeat(width - used),
            Style::default().bg(user_bg),
        ));
    }
}

fn render_overflow_badges(
    badges: Vec<(String, Color)>,
    width: usize,
    user_bg: Color,
) -> RenderedLine {
    let mut spans = vec![Span::styled("  ", Style::default().bg(user_bg))];
    for (index, (label, color)) in badges.into_iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled("  ", Style::default().bg(user_bg)));
        }
        spans.push(Span::styled(label, Style::default().fg(color).bg(user_bg)));
    }
    pad_user_row(&mut spans, width, user_bg);
    RenderedLine::plain(Line::from(spans), String::new(), 2, None)
}
