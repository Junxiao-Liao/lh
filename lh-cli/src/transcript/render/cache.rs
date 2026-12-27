use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use super::{
    blocks::{render_block, render_thinking},
    streaming::StreamingText,
};
use crate::{
    theme::Theme,
    transcript::{
        block::{Block, BlockId},
        model::Transcript,
        rendered_line::RenderedLine,
    },
};

const MAX_CACHED_BLOCKS_OF_OTHER_TRANSCRIPTS: usize = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BlockAppearance {
    version: u64,
    follows_another_block: bool,
    width: usize,
    brief_mode: bool,
    theme_id: u64,
    tick_bucket: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct StreamingAppearance {
    block_id: BlockId,
    width: usize,
    theme_id: u64,
}

struct StreamingBlock {
    appearance: StreamingAppearance,
    thinking: StreamingText,
    text: StreamingText,
}

impl StreamingBlock {
    fn new(appearance: StreamingAppearance) -> Self {
        Self {
            appearance,
            thinking: StreamingText::default(),
            text: StreamingText::default(),
        }
    }
}

pub(super) struct BlockRenderContext<'a> {
    pub(super) follows_another_block: bool,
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
    streaming: Option<StreamingBlock>,
}

impl RenderCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub(super) fn forget_other_transcripts(&mut self, transcript: &Transcript) {
        let shown = transcript.block_ids();
        if self.blocks.len() > shown.len() + MAX_CACHED_BLOCKS_OF_OTHER_TRANSCRIPTS {
            let shown: HashSet<BlockId> = shown.iter().copied().collect();
            self.blocks.retain(|block_id, _| shown.contains(block_id));
        }
    }

    pub(super) fn block_lines(
        &mut self,
        block_id: BlockId,
        version: u64,
        block: &Block,
        ctx: &BlockRenderContext<'_>,
    ) -> Vec<Arc<[RenderedLine]>> {
        if let Block::Streaming { thinking, text } = block {
            return self.render_streaming_block(block_id, thinking, text, ctx);
        }
        let tick_bucket = if matches!(block, Block::Tool { outcome: None, .. }) {
            ctx.tick / 2
        } else {
            0
        };
        let appearance = BlockAppearance {
            version,
            follows_another_block: ctx.follows_another_block,
            width: ctx.width,
            brief_mode: ctx.brief_mode,
            theme_id: ctx.theme_id,
            tick_bucket,
        };
        if let Some(rendered) = self.blocks.get(&block_id)
            && rendered.appearance == appearance
        {
            return vec![Arc::clone(&rendered.lines)];
        }
        let lines: Arc<[RenderedLine]> = Arc::from(render_block(block, ctx));
        self.blocks.insert(
            block_id,
            RenderedBlock {
                appearance,
                lines: Arc::clone(&lines),
            },
        );
        vec![lines]
    }

    fn render_streaming_block(
        &mut self,
        block_id: BlockId,
        thinking: &str,
        text: &str,
        ctx: &BlockRenderContext<'_>,
    ) -> Vec<Arc<[RenderedLine]>> {
        let width = ctx.width.max(12);
        let appearance = StreamingAppearance {
            block_id,
            width,
            theme_id: ctx.theme_id,
        };
        let mut streaming = self
            .streaming
            .take()
            .filter(|streaming| {
                streaming.appearance == appearance
                    && streaming.thinking.continues_with(thinking)
                    && streaming.text.continues_with(text)
            })
            .unwrap_or_else(|| StreamingBlock::new(appearance));
        let thinking_parts = if thinking.trim().is_empty() {
            Vec::new()
        } else if ctx.brief_mode {
            vec![Arc::from(render_thinking(thinking, width, true, ctx.theme))]
        } else {
            streaming
                .thinking
                .render_thinking(thinking, width, ctx.theme)
        };
        let parts = thinking_parts
            .into_iter()
            .chain(streaming.text.render_markdown(text, width, ctx.theme))
            .chain(std::iter::once(Arc::from([RenderedLine::empty()])))
            .collect();
        self.streaming = Some(streaming);
        parts
    }
}
