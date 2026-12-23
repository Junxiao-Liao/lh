use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    sync::Arc,
};

use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

use crate::{
    theme::Theme,
    ui::{
        PanelTone, box_lines,
        glyphs::{CALLOUT_BAR, COLLAPSED, CONTENT_GUTTER, EXPANDED, FOCUS_GUTTER, HAIRLINE},
        text::{display_width, truncate_ellipsis, wrap_with_joins},
    },
};

use super::{
    block::{Block, BlockId, SystemVisibility, ToolStatus},
    drag_selection::DragSelection,
    markdown::render_markdown,
    model::Transcript,
    rendered_line::RenderedLine,
    strings::{
        COMPACTED_DIVIDER, IN_SYSTEM_PROMPT_TAG, NOT_SENT_TAG, SENT_TAG, THINKING_HEADER,
        THOUGHT_SUMMARY,
    },
    tool_summary::render_tool,
};

const MAX_CACHE_ENTRIES: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct BlockCacheKey {
    block_id: BlockId,
    version: u64,
    width: usize,
    brief_mode: bool,
    theme_id: u64,
    tick_bucket: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StreamingPrefixKey {
    block_id: BlockId,
    prefix_len: usize,
    width: usize,
    theme_id: u64,
}

struct BlockRenderContext<'a> {
    width: usize,
    brief_mode: bool,
    theme: &'a Theme,
    theme_id: u64,
    tick: u64,
}

#[derive(Default)]
pub struct RenderCache {
    entries: HashMap<BlockCacheKey, Arc<[RenderedLine]>>,
    streaming_prefix: Option<(StreamingPrefixKey, Arc<[RenderedLine]>)>,
}

impl RenderCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.streaming_prefix = None;
    }

    fn block_lines(
        &mut self,
        block_id: BlockId,
        version: u64,
        block: &Block,
        ctx: &BlockRenderContext<'_>,
    ) -> Arc<[RenderedLine]> {
        if let Block::Streaming { thinking, text } = block {
            return self.render_streaming_block(block_id, thinking, text, ctx);
        }
        let tick_bucket = if matches!(
            block,
            Block::Tool {
                status: ToolStatus::Running,
                ..
            }
        ) {
            ctx.tick / 2
        } else {
            0
        };
        let key = BlockCacheKey {
            block_id,
            version,
            width: ctx.width,
            brief_mode: ctx.brief_mode,
            theme_id: ctx.theme_id,
            tick_bucket,
        };
        if let Some(lines) = self.entries.get(&key) {
            return Arc::clone(lines);
        }
        if self.entries.len() >= MAX_CACHE_ENTRIES {
            self.entries.clear();
        }
        let lines: Arc<[RenderedLine]> = Arc::from(render_block(
            block,
            ctx.width,
            ctx.brief_mode,
            ctx.theme,
            ctx.tick,
        ));
        self.entries.insert(key, Arc::clone(&lines));
        lines
    }

    fn render_streaming_block(
        &mut self,
        block_id: BlockId,
        thinking: &str,
        text: &str,
        ctx: &BlockRenderContext<'_>,
    ) -> Arc<[RenderedLine]> {
        let width = ctx.width.max(12);
        let mut lines = Vec::new();
        if !thinking.trim().is_empty() {
            lines.extend(render_thinking(thinking, width, ctx.brief_mode, ctx.theme));
        }
        if !text.is_empty() {
            if let Some(split_at) = stable_markdown_prefix_end(text) {
                let key = StreamingPrefixKey {
                    block_id,
                    prefix_len: split_at,
                    width,
                    theme_id: ctx.theme_id,
                };
                let prefix_lines = match &self.streaming_prefix {
                    Some((cached_key, cached_lines)) if *cached_key == key => {
                        Arc::clone(cached_lines)
                    }
                    _ => {
                        let rendered: Arc<[RenderedLine]> =
                            Arc::from(render_markdown(&text[..split_at], width, ctx.theme));
                        self.streaming_prefix = Some((key, Arc::clone(&rendered)));
                        rendered
                    }
                };
                lines.extend(prefix_lines.iter().cloned());
                let tail = &text[split_at..];
                if !tail.is_empty() {
                    lines.extend(render_markdown(tail, width, ctx.theme));
                }
            } else {
                lines.extend(render_markdown(text, width, ctx.theme));
            }
        }
        lines.push(RenderedLine::empty());
        Arc::from(lines)
    }
}

fn stable_markdown_prefix_end(text: &str) -> Option<usize> {
    let mut in_fence = false;
    let mut last_safe_boundary: Option<usize> = None;
    let mut offset = 0usize;
    let mut prev_blank = false;
    for raw in text.split_inclusive('\n') {
        let line = raw.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            prev_blank = false;
        } else if !in_fence && trimmed.is_empty() {
            if !prev_blank && offset > 0 {
                last_safe_boundary = Some(offset + raw.len());
            }
            prev_blank = true;
        } else {
            prev_blank = false;
        }
        offset += raw.len();
    }
    last_safe_boundary.filter(|&end| end < text.len())
}

#[derive(Clone, Debug)]
struct BlockLineRun {
    start_line: usize,
    lines: Arc<[RenderedLine]>,
}

#[derive(Clone, Debug, Default)]
pub struct RenderedLineIndex {
    runs: Vec<BlockLineRun>,
    total: usize,
}

impl RenderedLineIndex {
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    pub fn len(&self) -> usize {
        self.total
    }

    pub fn get(&self, absolute_line: usize) -> Option<&RenderedLine> {
        if absolute_line >= self.total || self.runs.is_empty() {
            return None;
        }
        let idx = self
            .runs
            .partition_point(|run| run.start_line <= absolute_line)
            .checked_sub(1)?;
        let run = self.runs.get(idx)?;
        let rel = absolute_line.checked_sub(run.start_line)?;
        run.lines.get(rel)
    }

    pub fn extract_markdown(&self, selection: &DragSelection) -> Option<String> {
        if !selection.is_non_empty() || self.total == 0 {
            return None;
        }
        let ((start_line, start_col), (end_line, end_col)) = selection.ordered();
        let last_valid = self.total.saturating_sub(1);
        let from = start_line.min(last_valid);
        let to = end_line.min(last_valid);
        let mut output = String::new();
        let mut has_prev = false;
        for abs_line in from..=to {
            let Some(rendered) = self.get(abs_line) else {
                continue;
            };
            let width = rendered.visible_width();
            let line_start = if abs_line == from { start_col } else { 0 };
            let line_end = if abs_line == to { end_col } else { width };
            let slice = rendered.slice_source(line_start, line_end);
            if has_prev {
                if let Some(join) = rendered.join_with_previous {
                    output.push_str(join);
                } else {
                    output.push('\n');
                }
            }
            output.push_str(slice);
            has_prev = true;
        }
        if output.is_empty() {
            None
        } else {
            Some(output)
        }
    }
}

pub struct RenderedViewport {
    pub lines: Vec<RenderedLine>,
    pub line_index: RenderedLineIndex,
    pub start_line: usize,
    pub total_lines: usize,
    pub clamped_offset: usize,
    pub toggleable_rows: Vec<(usize, usize)>,
}

fn theme_fingerprint(theme: &Theme) -> u64 {
    let mut hasher = DefaultHasher::new();
    theme.name.hash(&mut hasher);
    hasher.finish()
}

pub fn render_viewport(
    transcript: &Transcript,
    width: usize,
    height: usize,
    brief_mode: bool,
    theme: &Theme,
    cache: &mut RenderCache,
    tick: u64,
) -> RenderedViewport {
    let theme_id = theme_fingerprint(theme);
    let mut runs = Vec::with_capacity(transcript.blocks().len());
    let mut toggleable_rows = Vec::new();
    let mut total_lines = 0usize;
    for (block_index, block) in transcript.blocks().iter().enumerate() {
        let (block_id, version) = transcript
            .block_meta(block_index)
            .unwrap_or((BlockId(block_index as u64), 0));
        let block_brief = transcript.is_block_brief(block_index, brief_mode);
        let block_start = total_lines;
        let toggleable = matches!(block, Block::Tool { .. })
            || matches!(
                block,
                Block::Assistant {
                    thinking: Some(thinking),
                    ..
                } if !thinking.trim().is_empty()
            )
            || matches!(
                block,
                Block::Streaming { thinking, .. } if !thinking.trim().is_empty()
            );
        if toggleable {
            toggleable_rows.push((block_start, block_index));
        }
        let block_ctx = BlockRenderContext {
            width,
            brief_mode: block_brief,
            theme,
            theme_id,
            tick,
        };
        let block_lines = cache.block_lines(block_id, version, block, &block_ctx);
        total_lines += block_lines.len();
        runs.push(BlockLineRun {
            start_line: block_start,
            lines: block_lines,
        });
    }
    let (start_line, clamped_offset) = transcript.resolve_scroll(total_lines, height);
    let end = (start_line + height).min(total_lines);
    let mut lines = Vec::with_capacity(end.saturating_sub(start_line));
    if start_line < end && !runs.is_empty() {
        let first_run = runs
            .partition_point(|run| run.start_line <= start_line)
            .saturating_sub(1);
        for run in &runs[first_run..] {
            if run.start_line >= end {
                break;
            }
            let run_end = run.start_line + run.lines.len();
            if run_end <= start_line {
                continue;
            }
            let slice_start = start_line.saturating_sub(run.start_line);
            let slice_end = end.min(run_end).saturating_sub(run.start_line);
            lines.extend(run.lines[slice_start..slice_end].iter().cloned());
        }
    }
    let line_index = RenderedLineIndex {
        runs,
        total: total_lines,
    };
    RenderedViewport {
        lines,
        line_index,
        start_line,
        total_lines,
        clamped_offset,
        toggleable_rows,
    }
}

pub fn total_lines(
    transcript: &Transcript,
    width: usize,
    brief_mode: bool,
    theme: &Theme,
    cache: &mut RenderCache,
    tick: u64,
) -> usize {
    let theme_id = theme_fingerprint(theme);
    transcript
        .blocks()
        .iter()
        .enumerate()
        .map(|(block_index, block)| {
            let (block_id, version) = transcript
                .block_meta(block_index)
                .unwrap_or((BlockId(block_index as u64), 0));
            let block_brief = transcript.is_block_brief(block_index, brief_mode);
            let block_ctx = BlockRenderContext {
                width,
                brief_mode: block_brief,
                theme,
                theme_id,
                tick,
            };
            cache
                .block_lines(block_id, version, block, &block_ctx)
                .len()
        })
        .sum()
}

fn render_block(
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

fn render_plan(entries: &[lh_core::api::session::PlanEntry], width: usize, theme: &Theme) -> Vec<RenderedLine> {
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
