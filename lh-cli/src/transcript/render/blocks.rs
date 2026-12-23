use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{
    theme::Theme,
    transcript::{
        block::{Block, SystemVisibility},
        markdown::render_markdown,
        rendered_line::RenderedLine,
        strings::{
            COMPACTED_DIVIDER, IN_SYSTEM_PROMPT_TAG, NOT_SENT_TAG, SENT_TAG, THINKING_HEADER,
            THOUGHT_SUMMARY,
        },
        tool_summary::{ToolRenderSpec, render_tool},
    },
    ui::{
        PanelTone, box_lines,
        glyphs::{CALLOUT_BAR, COLLAPSED, CONTENT_GUTTER, EXPANDED, FOCUS_GUTTER, HAIRLINE},
        text::{display_width, truncate_ellipsis, wrap_with_joins},
    },
};

pub(super) fn render_block(
    block: &Block,
    width: usize,
    brief_mode: bool,
    theme: &Theme,
    tick: u64,
) -> Vec<RenderedLine> {
    let width = width.max(12);
    match block {
        Block::User { text } => {
            let mut lines = vec![RenderedLine::plain(
                Line::from(Span::styled(
                    HAIRLINE.repeat(width),
                    Style::default().fg(theme.border),
                )),
                String::new(),
                0,
                None,
            )];
            let avail = width.saturating_sub(2).max(8);
            let compact = crate::skills::compact_invocation(text);
            let display = compact
                .as_ref()
                .map(|(compact, _)| compact.as_str())
                .unwrap_or(text.as_str());
            let badge = compact.as_ref().map(|(_, name)| {
                rust_i18n::t!(crate::skills::strings::BADGE, name = name).to_string()
            });
            let mut pending_badge = badge;
            for (index, (segment, join)) in wrap_with_joins(display, avail).into_iter().enumerate()
            {
                let prefix = if index == 0 { FOCUS_GUTTER } else { "  " };
                let user_bg = theme.surface_raised;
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
                if index == 0
                    && let Some(label) = pending_badge.as_ref()
                {
                    let inline = format!("  {label}");
                    if display_width(&segment) + display_width(&inline) <= avail {
                        spans.push(Span::styled(
                            inline,
                            Style::default().fg(theme.text_faint).bg(user_bg),
                        ));
                        pending_badge = None;
                    }
                }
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
                lines.push(RenderedLine::plain(Line::from(spans), segment, 2, join));
            }
            if let Some(label) = pending_badge {
                lines.push(RenderedLine::plain(
                    Line::from(vec![
                        Span::raw("  "),
                        Span::styled(label, Style::default().fg(theme.text_faint)),
                    ]),
                    String::new(),
                    2,
                    None,
                ));
            }
            lines.push(RenderedLine::empty());
            lines
        }
        Block::Assistant { thinking, text } => {
            let mut lines = Vec::new();
            if let Some(thought) = thinking
                && !thought.trim().is_empty()
            {
                lines.extend(render_thinking(thought, width, brief_mode, theme));
            }
            if !text.is_empty() {
                lines.extend(render_markdown(text, width, theme));
            }
            lines.push(RenderedLine::empty());
            lines
        }
        Block::Streaming { thinking, text } => {
            let mut lines = Vec::new();
            if !thinking.trim().is_empty() {
                lines.extend(render_thinking(thinking, width, brief_mode, theme));
            }
            if !text.is_empty() {
                lines.extend(render_markdown(text, width, theme));
            }
            lines.push(RenderedLine::empty());
            lines
        }
        Block::System { text, visibility } => {
            let mut lines = Vec::new();
            match visibility {
                SystemVisibility::CompactionDivider => {
                    let divider_text = rust_i18n::t!(COMPACTED_DIVIDER).to_string();
                    let divider = format!("{h}{h}{h} {divider_text} {h}{h}{h}", h = HAIRLINE);
                    if display_width(&divider) <= width {
                        let spans = vec![
                            Span::styled(HAIRLINE.repeat(3), Style::default().fg(theme.border)),
                            Span::styled(
                                format!(" {divider_text} "),
                                Style::default().fg(theme.text_muted),
                            ),
                            Span::styled(HAIRLINE.repeat(3), Style::default().fg(theme.border)),
                        ];
                        lines.push(RenderedLine::plain(Line::from(spans), divider, 0, None));
                    } else {
                        for (segment, join) in wrap_with_joins(&divider_text, width) {
                            lines.push(RenderedLine::plain(
                                Line::from(Span::styled(
                                    segment.clone(),
                                    Style::default().fg(theme.text_muted),
                                )),
                                segment,
                                0,
                                join,
                            ));
                        }
                    }
                    if !text.trim().is_empty() {
                        for (segment, join) in wrap_with_joins(text, width) {
                            lines.push(RenderedLine::plain(
                                Line::from(Span::styled(
                                    segment.clone(),
                                    Style::default()
                                        .fg(theme.text_muted)
                                        .add_modifier(Modifier::ITALIC),
                                )),
                                segment,
                                0,
                                join,
                            ));
                        }
                    }
                }
                SystemVisibility::LocalNotSent | SystemVisibility::SentToModel => {
                    let (tag, tag_color) = match visibility {
                        SystemVisibility::LocalNotSent => {
                            (rust_i18n::t!(NOT_SENT_TAG).to_string(), theme.text_faint)
                        }
                        SystemVisibility::SentToModel => {
                            (rust_i18n::t!(SENT_TAG).to_string(), theme.accent)
                        }
                        SystemVisibility::CompactionDivider => unreachable!(),
                    };
                    lines.push(RenderedLine::plain(
                        Line::from(vec![
                            Span::styled(CALLOUT_BAR, Style::default().fg(theme.border)),
                            Span::styled(
                                tag,
                                Style::default()
                                    .fg(tag_color)
                                    .add_modifier(Modifier::ITALIC),
                            ),
                        ]),
                        String::new(),
                        2,
                        None,
                    ));
                    for (segment, join) in wrap_with_joins(text, width.saturating_sub(2).max(8)) {
                        lines.push(RenderedLine::plain(
                            Line::from(vec![
                                Span::styled(CALLOUT_BAR, Style::default().fg(theme.border)),
                                Span::styled(
                                    segment.clone(),
                                    Style::default()
                                        .fg(theme.text_muted)
                                        .add_modifier(Modifier::ITALIC),
                                ),
                            ]),
                            segment,
                            2,
                            join,
                        ));
                    }
                }
            }
            lines.push(RenderedLine::empty());
            lines
        }
        Block::Plan { entries } => render_plan(entries, width, theme),
        Block::Tool {
            tool_name,
            operation,
            status,
            duration_ms,
            output,
            output_file,
            live_tail,
            masked,
            ..
        } => {
            let mut lines = render_tool(
                ToolRenderSpec {
                    tool_name,
                    operation,
                    status: *status,
                    duration_ms: *duration_ms,
                    output: output.as_deref(),
                    output_file: output_file.as_deref(),
                    live_tail: live_tail.as_deref(),
                    masked: *masked,
                    brief_mode,
                },
                width,
                theme,
                tick,
            );
            lines.push(RenderedLine::empty());
            lines
        }
    }
}

pub(super) fn render_thinking(
    thinking: &str,
    width: usize,
    brief_mode: bool,
    theme: &Theme,
) -> Vec<RenderedLine> {
    let line_count = thinking.lines().count();
    if brief_mode {
        let summary = format!(
            "{COLLAPSED}{}",
            rust_i18n::t!(THOUGHT_SUMMARY, count = line_count.to_string())
        );
        return vec![RenderedLine::plain(
            Line::from(Span::styled(
                truncate_ellipsis(&summary, width),
                Style::default()
                    .fg(theme.text_faint)
                    .add_modifier(Modifier::ITALIC),
            )),
            String::new(),
            0,
            None,
        )];
    }
    let header = format!("{EXPANDED}{}", rust_i18n::t!(THINKING_HEADER));
    let mut lines = vec![RenderedLine::plain(
        Line::from(Span::styled(
            header,
            Style::default()
                .fg(theme.text_faint)
                .add_modifier(Modifier::ITALIC),
        )),
        String::new(),
        0,
        None,
    )];
    let avail = width.saturating_sub(2).max(8);
    for (segment, join) in wrap_with_joins(thinking, avail) {
        let line = Line::from(vec![
            Span::styled(CONTENT_GUTTER, Style::default().fg(theme.text_faint)),
            Span::styled(
                segment.clone(),
                Style::default()
                    .fg(theme.text_muted)
                    .add_modifier(Modifier::ITALIC),
            ),
        ]);
        lines.push(RenderedLine::plain(line, segment, 2, join));
    }
    lines
}

fn render_plan(
    entries: &[lh_core::api::session::PlanEntry],
    width: usize,
    theme: &Theme,
) -> Vec<RenderedLine> {
    let box_width = width.max(12);
    let inner_width = box_width.saturating_sub(4).max(1);
    let header_text = format!(
        "{} {}",
        crate::plans::header(entries),
        rust_i18n::t!(IN_SYSTEM_PROMPT_TAG)
    );
    let mut content = Vec::new();
    for (segment, join) in wrap_with_joins(&header_text, inner_width) {
        content.push((
            Line::from(Span::styled(
                segment.clone(),
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD),
            )),
            segment,
            0usize,
            join,
        ));
    }
    let entry_width = inner_width.saturating_sub(2).max(1);
    for entry in entries {
        let style = Style::default().fg(crate::plans::status_color(entry.status, theme));
        let entry_text = crate::plans::entry_line(entry);
        for (position, (wrapped, join)) in wrap_with_joins(&entry_text, entry_width)
            .into_iter()
            .enumerate()
        {
            let prefix = if position == 0 { "" } else { "  " };
            content.push((
                Line::from(vec![
                    Span::raw(prefix),
                    Span::styled(wrapped.clone(), style),
                ]),
                wrapped,
                prefix.len(),
                join,
            ));
        }
    }
    let boxed = box_lines(
        None,
        None,
        content.iter().map(|(line, _, _, _)| line.clone()).collect(),
        box_width,
        false,
        PanelTone::Default,
        theme,
    );
    let mut lines = Vec::new();
    for (index, line) in boxed.into_iter().enumerate() {
        if index == 0 || index > content.len() {
            lines.push(RenderedLine::plain(line, String::new(), 0, None));
        } else {
            let (_, source, gutter, join) = &content[index - 1];
            lines.push(RenderedLine::plain(line, source.clone(), gutter + 2, *join));
        }
    }
    lines.push(RenderedLine::empty());
    lines
}
