use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use super::blocks::{render_block, render_thinking};
use crate::{
    theme::Theme,
    transcript::{
        block::{Block, BlockId, ToolStatus},
        markdown::render_markdown,
        model::{DEFAULT_BLOCK_LIMIT, Transcript},
        rendered_line::RenderedLine,
    },
};

const MAX_CACHED_BLOCKS: usize = 2 * DEFAULT_BLOCK_LIMIT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BlockAppearance {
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

pub(super) struct BlockRenderContext<'a> {
    pub(super) width: usize,
    pub(super) brief_mode: bool,
    pub(super) theme: &'a Theme,
    pub(super) theme_id: u64,
    pub(super) tick: u64,
}

struct RenderedBlock {
    appearance: BlockAppearance,
    lines: Arc<[RenderedLine]>,
}

#[derive(Default)]
pub struct RenderCache {
    blocks: HashMap<BlockId, RenderedBlock>,
    streaming_prefix: Option<(StreamingPrefixKey, Arc<[RenderedLine]>)>,
}

impl RenderCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub(super) fn forget_other_transcripts(&mut self, transcript: &Transcript) {
        if self.blocks.len() > MAX_CACHED_BLOCKS {
            let shown: HashSet<BlockId> = transcript.block_ids().iter().copied().collect();
            self.blocks.retain(|block_id, _| shown.contains(block_id));
        }
    }

    pub(super) fn block_lines(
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
        let appearance = BlockAppearance {
            version,
            width: ctx.width,
            brief_mode: ctx.brief_mode,
            theme_id: ctx.theme_id,
            tick_bucket,
        };
        if let Some(rendered) = self.blocks.get(&block_id)
            && rendered.appearance == appearance
        {
            return Arc::clone(&rendered.lines);
        }
        let lines: Arc<[RenderedLine]> = Arc::from(render_block(
            block,
            ctx.width,
            ctx.brief_mode,
            ctx.theme,
            ctx.tick,
        ));
        self.blocks.insert(
            block_id,
            RenderedBlock {
                appearance,
                lines: Arc::clone(&lines),
            },
        );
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
