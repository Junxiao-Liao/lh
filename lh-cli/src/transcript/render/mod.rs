mod blocks;
mod cache;

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    sync::Arc,
};

use self::cache::BlockRenderContext;
pub use self::cache::RenderCache;
use crate::{
    theme::Theme,
    transcript::{
        block::{Block, BlockId},
        drag_selection::DragSelection,
        model::Transcript,
        rendered_line::RenderedLine,
    },
};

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

pub struct ViewportSpec<'a> {
    pub transcript: &'a Transcript,
    pub width: usize,
    pub height: usize,
    pub brief_mode: bool,
    pub theme: &'a Theme,
    pub tick: u64,
}

pub fn render_viewport(spec: &ViewportSpec<'_>, cache: &mut RenderCache) -> RenderedViewport {
    let ViewportSpec {
        transcript,
        width,
        height,
        brief_mode,
        theme,
        tick,
    } = *spec;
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
            || matches!(block, Block::Notice(notice) if notice.body.trim() != notice.excerpt.trim())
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
            follows_another_block: block_index > 0,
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
        for run in runs.get(first_run..).unwrap_or(&[]) {
            if run.start_line >= end {
                break;
            }
            let run_end = run.start_line + run.lines.len();
            if run_end <= start_line {
                continue;
            }
            let slice_start = start_line.saturating_sub(run.start_line);
            let slice_end = end.min(run_end).saturating_sub(run.start_line);
            if let Some(slice) = run.lines.get(slice_start..slice_end) {
                lines.extend(slice.iter().cloned());
            }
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
                follows_another_block: block_index > 0,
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
