use lh_core::api::session::SessionNotice;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::cache::BlockRenderContext;
use crate::{
    theme::Theme,
    transcript::{
        block::Block,
        markdown::render_markdown,
        rendered_line::RenderedLine,
        strings::{COMPACTED_DIVIDER, STATUS_INTERRUPTED, THINKING_HEADER, THOUGHT_SUMMARY},
        tool_summary::{ToolRenderSpec, line_count_label, render_tool},
    },
    ui::{
        PanelTone, box_lines,
        glyphs::{
            BACKGROUND, CALLOUT_BAR, COLLAPSED, CONTENT_GUTTER, EMPTY_GUTTER, ERROR_GUTTER,
            EXPANDED, FOCUS_GUTTER, HAIRLINE, INTERRUPTED,
        },
        text::{display_width, truncate_ellipsis, wrap_metadata_with_joins, wrap_with_joins},
    },
};

pub(super) fn render_block(block: &Block, context: &BlockRenderContext<'_>) -> Vec<RenderedLine> {
    let BlockRenderContext {
        follows_another_block,
        brief_mode,
        theme,
        tick,
        ..
    } = *context;
    let width = context.width.max(12);
    match block {
        Block::User { text } => render_user_block(text, follows_another_block, width, theme),
        Block::Assistant {
            thinking,
            text,
            interrupted,
        } => {
            let mut lines =
                render_assistant_block(thinking.as_deref(), text, width, brief_mode, theme);
            if *interrupted {
                lines.push(interrupted_mark(theme));
            }
            lines.push(RenderedLine::empty());
            lines
        }
        Block::Streaming { thinking, text } => {
            let mut lines =
                render_assistant_block(Some(thinking.as_str()), text, width, brief_mode, theme);
            lines.push(RenderedLine::empty());
            lines
        }
        Block::Notice(notice) => render_notice(notice, width, brief_mode, theme),
        Block::Message { text, is_error } => render_message(text, *is_error, width, theme),
        Block::CompactionDivider => render_compaction_divider(width, theme),
        Block::Plan { entries } => render_plan(entries, width, theme),
        Block::Tool {
            tool_name,
            operation,
            outcome,
            duration_ms,
            output,
            output_file,
            live_tail,
            masked,
            ..
        } => {
            let mut lines = render_tool(
                &ToolRenderSpec {
                    tool_name,
                    operation,
                    outcome: *outcome,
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

fn render_user_block(
    text: &str,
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
    let mut pending_badge = compact
        .as_ref()
        .map(|(_, name)| rust_i18n::t!(crate::skills::strings::BADGE, name = name).to_string());
    for (index, (segment, join)) in wrap_with_joins(display, avail).into_iter().enumerate() {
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

fn render_assistant_block(
    thinking: Option<&str>,
    text: &str,
    width: usize,
    brief_mode: bool,
    theme: &Theme,
) -> Vec<RenderedLine> {
    let mut lines = Vec::new();
    if let Some(thought) = thinking
        && !thought.trim().is_empty()
    {
        lines.extend(render_thinking(thought, width, brief_mode, theme));
    }
    if !text.is_empty() {
        lines.extend(render_markdown(text, width, theme));
    }
    lines
}

fn interrupted_mark(theme: &Theme) -> RenderedLine {
    let mark = format!("{INTERRUPTED} {}", rust_i18n::t!(STATUS_INTERRUPTED));
    RenderedLine::plain(
        Line::from(Span::styled(mark, Style::default().fg(theme.warning))),
        String::new(),
        0,
        None,
    )
}

fn render_notice(
    notice: &SessionNotice,
    width: usize,
    brief_mode: bool,
    theme: &Theme,
) -> Vec<RenderedLine> {
    let body_is_longer = notice.body.trim() != notice.excerpt.trim();
    let size = if body_is_longer && brief_mode {
        let count = line_count_label(notice.body.trim().lines().count());
        format!(" · {count}")
    } else {
        String::new()
    };
    let title_width = width.saturating_sub(display_width(&size) + 4).max(8);
    let title_is_longer = display_width(&notice.title) > title_width;
    let fold = match (body_is_longer || title_is_longer, brief_mode) {
        (false, _) => EMPTY_GUTTER,
        (true, true) => COLLAPSED,
        (true, false) => EXPANDED,
    };
    let title_rows = if brief_mode {
        vec![(truncate_ellipsis(&notice.title, title_width), None)]
    } else {
        wrap_with_joins(&notice.title, title_width)
    };
    let mark = format!("{BACKGROUND} ");
    let mut lines = Vec::new();
    for (index, (row, join)) in title_rows.into_iter().enumerate() {
        let (fold, mark) = if index == 0 {
            (fold, mark.clone())
        } else {
            (EMPTY_GUTTER, EMPTY_GUTTER.to_owned())
        };
        lines.push(RenderedLine::plain(
            Line::from(vec![
                Span::styled(fold, Style::default().fg(theme.text_faint)),
                Span::styled(
                    mark,
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    row.clone(),
                    Style::default()
                        .fg(theme.title)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(size.clone(), Style::default().fg(theme.text_faint)),
            ]),
            if brief_mode {
                notice.title.clone()
            } else {
                row
            },
            4,
            join,
        ));
    }
    let shown = if brief_mode {
        &notice.excerpt
    } else {
        &notice.body
    };
    push_guttered_text(
        &mut lines,
        shown.trim(),
        &GutteredText {
            gutter: CONTENT_GUTTER,
            continued_gutter: CONTENT_GUTTER,
            gutter_style: Style::default().fg(theme.text_faint),
            style: Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::ITALIC),
        },
        width,
    );
    lines.push(RenderedLine::empty());
    lines
}

fn render_message(text: &str, is_error: bool, width: usize, theme: &Theme) -> Vec<RenderedLine> {
    let mut lines = Vec::new();
    let look = if is_error {
        GutteredText {
            gutter: ERROR_GUTTER,
            continued_gutter: EMPTY_GUTTER,
            gutter_style: Style::default()
                .fg(theme.error)
                .add_modifier(Modifier::BOLD),
            style: Style::default().fg(theme.error),
        }
    } else {
        GutteredText {
            gutter: CALLOUT_BAR,
            continued_gutter: CALLOUT_BAR,
            gutter_style: Style::default().fg(theme.border),
            style: Style::default()
                .fg(theme.text_muted)
                .add_modifier(Modifier::ITALIC),
        }
    };
    push_guttered_text(&mut lines, text, &look, width);
    lines.push(RenderedLine::empty());
    lines
}

struct GutteredText {
    gutter: &'static str,
    continued_gutter: &'static str,
    gutter_style: Style,
    style: Style,
}

fn push_guttered_text(
    lines: &mut Vec<RenderedLine>,
    text: &str,
    look: &GutteredText,
    width: usize,
) {
    if text.is_empty() {
        return;
    }
    let rows = wrap_with_joins(text, width.saturating_sub(2).max(8));
    for (index, (segment, join)) in rows.into_iter().enumerate() {
        let gutter = if index == 0 {
            look.gutter
        } else {
            look.continued_gutter
        };
        lines.push(RenderedLine::plain(
            Line::from(vec![
                Span::styled(gutter, look.gutter_style),
                Span::styled(segment.clone(), look.style),
            ]),
            segment,
            2,
            join,
        ));
    }
}

fn render_compaction_divider(width: usize, theme: &Theme) -> Vec<RenderedLine> {
    let label = rust_i18n::t!(COMPACTED_DIVIDER);
    let rule = HAIRLINE.repeat(3);
    let divider = truncate_ellipsis(&format!("{rule} {label} {rule}"), width);
    vec![
        RenderedLine::plain(
            Line::from(Span::styled(
                divider.clone(),
                Style::default().fg(theme.text_muted),
            )),
            divider,
            0,
            None,
        ),
        RenderedLine::empty(),
    ]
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
            rust_i18n::t!(THOUGHT_SUMMARY, lines = line_count_label(line_count))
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
    std::iter::once(render_thinking_header(theme))
        .chain(render_thinking_text(thinking, width, theme))
        .collect()
}

pub(super) fn render_thinking_header(theme: &Theme) -> RenderedLine {
    RenderedLine::plain(
        Line::from(Span::styled(
            format!("{EXPANDED}{}", rust_i18n::t!(THINKING_HEADER)),
            Style::default()
                .fg(theme.text_faint)
                .add_modifier(Modifier::ITALIC),
        )),
        String::new(),
        0,
        None,
    )
}

pub(super) fn render_thinking_text(
    thinking: &str,
    width: usize,
    theme: &Theme,
) -> impl Iterator<Item = RenderedLine> {
    let gutter = Style::default().fg(theme.text_faint);
    let style = Style::default()
        .fg(theme.text_muted)
        .add_modifier(Modifier::ITALIC);
    wrap_with_joins(thinking, width.saturating_sub(2).max(8))
        .into_iter()
        .map(move |(segment, join)| {
            let line = Line::from(vec![
                Span::styled(CONTENT_GUTTER, gutter),
                Span::styled(segment.clone(), style),
            ]);
            RenderedLine::plain(line, segment, 2, join)
        })
}

fn render_plan(
    entries: &[lh_core::api::session::PlanEntry],
    width: usize,
    theme: &Theme,
) -> Vec<RenderedLine> {
    let box_width = width.max(12);
    let inner_width = box_width.saturating_sub(4).max(1);
    let header_text = crate::plans::summary(entries);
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
        for (position, (wrapped, join)) in wrap_metadata_with_joins(&entry_text, entry_width)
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
        if let Some((_, source, gutter, join)) = index.checked_sub(1).and_then(|i| content.get(i)) {
            lines.push(RenderedLine::plain(line, source.clone(), gutter + 2, *join));
        } else {
            lines.push(RenderedLine::plain(line, String::new(), 0, None));
        }
    }
    lines.push(RenderedLine::empty());
    lines
}
