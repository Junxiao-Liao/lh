use std::collections::HashMap;

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use super::{
    block::{Block, SystemVisibility},
    markdown::{display_width, render_markdown, wrap_with_joins},
    rendered_line::RenderedLine,
    tool_summary::render_tool,
};
use crate::{
    theme::Theme,
    ui::{
        PanelTone, box_lines,
        glyphs::{CALLOUT_BAR, COLLAPSED, CONTENT_GUTTER, EXPANDED, FOCUS_GUTTER, HAIRLINE},
    },
};

const MAX_CACHE_ENTRIES: usize = 2048;

#[derive(Default)]
pub struct RenderCache {
    entries: HashMap<String, Vec<RenderedLine>>,
}

impl RenderCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn block_lines(
        &mut self,
        block: &Block,
        width: usize,
        brief_mode: bool,
        reasoning_resent: bool,
        theme: &Theme,
        tick: u64,
    ) -> Vec<RenderedLine> {
        if matches!(block, Block::Streaming { .. }) {
            return render_block(block, width, brief_mode, reasoning_resent, theme, tick);
        }
        let tick_key = if matches!(block, Block::Tool { status: super::block::ToolStatus::Running, .. }) {
            tick / 2
        } else {
            0
        };
        let key = format!(
            "{}:{width}:{brief_mode}:{reasoning_resent}:{tick_key}:{}",
            theme.name,
            block.signature()
        );
        if let Some(lines) = self.entries.get(&key) {
            return lines.clone();
        }
        if self.entries.len() >= MAX_CACHE_ENTRIES {
            self.entries.clear();
        }
        let lines = render_block(block, width, brief_mode, reasoning_resent, theme, tick);
        self.entries.insert(key, lines.clone());
        lines
    }
}

pub struct RenderedViewport {
    pub lines: Vec<RenderedLine>,
    pub all_lines: Vec<RenderedLine>,
    pub start_line: usize,
    pub total_lines: usize,
    pub clamped_offset: usize,
    pub toggleable_rows: Vec<(usize, usize)>,
}

#[allow(clippy::too_many_arguments)]
pub fn render_viewport(
    transcript: &super::model::Transcript,
    width: usize,
    height: usize,
    brief_mode: bool,
    reasoning_resent: bool,
    theme: &Theme,
    cache: &mut RenderCache,
    tick: u64,
) -> RenderedViewport {
    let mut all_lines = Vec::new();
    let mut toggleable_rows = Vec::new();
    for (block_index, block) in transcript.blocks().iter().enumerate() {
        let block_brief = transcript.is_block_brief(block_index, brief_mode);
        let block_start = all_lines.len();
        let toggleable = matches!(block, Block::Tool { .. })
            || matches!(
                block,
                Block::Assistant {
                    thinking: Some(thinking),
                    ..
                } if !thinking.trim().is_empty()
            );
        if toggleable {
            toggleable_rows.push((block_start, block_index));
        }
        all_lines.extend(cache.block_lines(
            block,
            width,
            block_brief,
            reasoning_resent,
            theme,
            tick,
        ));
    }
    let total_lines = all_lines.len();
    let max_offset = total_lines.saturating_sub(height);
    let clamped_offset = transcript.scroll_offset().min(max_offset);
    let end = total_lines.saturating_sub(clamped_offset);
    let start_line = end.saturating_sub(height);
    let lines = all_lines[start_line..end].to_vec();
    RenderedViewport {
        lines,
        all_lines,
        start_line,
        total_lines,
        clamped_offset,
        toggleable_rows,
    }
}

pub fn total_lines(
    transcript: &super::model::Transcript,
    width: usize,
    brief_mode: bool,
    reasoning_resent: bool,
    theme: &Theme,
    cache: &mut RenderCache,
    tick: u64,
) -> usize {
    transcript
        .blocks()
        .iter()
        .map(|block| {
            cache
                .block_lines(block, width, brief_mode, reasoning_resent, theme, tick)
                .len()
        })
        .sum()
}

fn render_block(
    block: &Block,
    width: usize,
    brief_mode: bool,
    reasoning_resent: bool,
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
        Block::Assistant { thinking, text } => {
            let mut lines = Vec::new();
            if let Some(thought) = thinking
                && !thought.trim().is_empty()
            {
                lines.extend(render_thinking(
                    thought,
                    width,
                    brief_mode,
                    reasoning_resent,
                    theme,
                ));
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
                lines.extend(render_thinking(
                    thinking,
                    width,
                    brief_mode,
                    reasoning_resent,
                    theme,
                ));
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
                    let divider = format!(
                        "{h}{h}{h} compacted · above summarized {h}{h}{h}",
                        h = HAIRLINE
                    );
                    let display = truncate(&divider, width);
                    let spans = if let Some((left, rest)) =
                        display.split_once(" compacted · above summarized ")
                    {
                        vec![
                            Span::styled(left.to_owned(), Style::default().fg(theme.border)),
                            Span::styled(
                                " compacted · above summarized ",
                                Style::default().fg(theme.text_muted),
                            ),
                            Span::styled(rest.to_owned(), Style::default().fg(theme.border)),
                        ]
                    } else {
                        vec![Span::styled(display, Style::default().fg(theme.text_muted))]
                    };
                    lines.push(RenderedLine::plain(
                        Line::from(spans),
                        divider,
                        0,
                        None,
                    ));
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
                        SystemVisibility::LocalNotSent => ("[not sent to model]", theme.text_faint),
                        SystemVisibility::SentToModel => ("[sent to model]", theme.accent),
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
                tool_name,
                operation,
                *status,
                *duration_ms,
                output.as_deref(),
                output_file.as_deref(),
                live_tail.as_deref(),
                *masked,
                brief_mode,
                width,
                theme,
                tick,
            );
            lines.push(RenderedLine::empty());
            lines
        }
    }
}

fn render_thinking(
    thinking: &str,
    width: usize,
    brief_mode: bool,
    reasoning_resent: bool,
    theme: &Theme,
) -> Vec<RenderedLine> {
    let line_count = thinking.lines().count();
    let ctx_tag = if reasoning_resent {
        "[sent to model]"
    } else {
        "[not resent to model]"
    };
    if brief_mode {
        let summary = format!("{COLLAPSED}thought ({line_count} lines · ctrl+o full) {ctx_tag}");
        return vec![RenderedLine::plain(
            Line::from(Span::styled(
                truncate(&summary, width),
                Style::default()
                    .fg(theme.text_faint)
                    .add_modifier(Modifier::ITALIC),
            )),
            String::new(),
            0,
            None,
        )];
    }
    let header = format!("{EXPANDED}thinking {ctx_tag}");
    let mut lines = vec![RenderedLine::plain(
        Line::from(Span::styled(
            truncate(&header, width),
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
    entries: &[lh_core::PlanEntry],
    width: usize,
    theme: &Theme,
) -> Vec<RenderedLine> {
    let header_text = format!("{} [in system prompt]", crate::plans::header(entries));
    let mut content = vec![
        (
            Line::from(Span::styled(
                truncate(&header_text, width.saturating_sub(4).max(8)),
                Style::default()
                    .fg(theme.text_strong)
                    .add_modifier(Modifier::BOLD),
            )),
            header_text,
            0usize,
            None,
        )
    ];
    for entry in entries {
        let style = Style::default().fg(crate::plans::status_color(entry.status, theme));
        let entry_text = crate::plans::entry_line(entry);
        for (position, (wrapped, join)) in wrap_with_joins(&entry_text, width.saturating_sub(6).max(8))
            .into_iter()
            .enumerate()
        {
            let prefix = if position == 0 { "" } else { "  " };
            content.push((
                Line::from(vec![
                    Span::raw(prefix),
                    Span::styled(wrapped.clone(), style),
                ]),
                if position == 0 { entry_text.clone() } else { wrapped },
                prefix.len(),
                join,
            ));
        }
    }
    let boxed = box_lines(
        None,
        None,
        content.iter().map(|(line, _, _, _)| line.clone()).collect(),
        width.max(12),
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
            lines.push(RenderedLine::plain(
                line,
                source.clone(),
                gutter + 2,
                *join,
            ));
        }
    }
    lines.push(RenderedLine::empty());
    lines
}

fn truncate(text: &str, width: usize) -> String {
    if display_width(text) <= width {
        return text.to_owned();
    }
    let mut result = String::new();
    let mut used = 0;
    for character in text.chars() {
        let char_width = unicode_width::UnicodeWidthChar::width(character).unwrap_or(0);
        if used + char_width > width.saturating_sub(1) {
            break;
        }
        result.push(character);
        used += char_width;
    }
    result.push('…');
    result
}
