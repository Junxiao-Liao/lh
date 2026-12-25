use std::{
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
};

use lh_core::api::session::{PlanEntry, ToolOutcome};

use super::block::{Block, BlockId};

pub const DEFAULT_BLOCK_LIMIT: usize = 2000;

static NEXT_BLOCK_ID: AtomicU64 = AtomicU64::new(1);

fn next_block_id() -> BlockId {
    BlockId(NEXT_BLOCK_ID.fetch_add(1, Ordering::Relaxed))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScrollPosition {
    FollowBottom,
    UnpinnedFromBottom(usize),
    PinnedTop(usize),
}

#[derive(Clone, Debug)]
pub struct Transcript {
    blocks: Vec<Block>,
    ids: Vec<BlockId>,
    versions: Vec<u64>,
    limit: usize,
    scroll_position: ScrollPosition,
    fold_overrides: HashSet<BlockId>,
}

impl Transcript {
    pub fn new(limit: usize) -> Self {
        Self {
            blocks: Vec::new(),
            ids: Vec::new(),
            versions: Vec::new(),
            limit,
            scroll_position: ScrollPosition::FollowBottom,
            fold_overrides: HashSet::new(),
        }
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn block_meta(&self, index: usize) -> Option<(BlockId, u64)> {
        Some((*self.ids.get(index)?, *self.versions.get(index)?))
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    pub fn has_user_message(&self) -> bool {
        self.blocks
            .iter()
            .any(|block| matches!(block, Block::User { .. }))
    }

    pub fn push(&mut self, block: Block) {
        self.push_with_id(block, next_block_id());
    }

    fn push_with_id(&mut self, block: Block, id: BlockId) {
        self.blocks.push(block);
        self.ids.push(id);
        self.versions.push(0);
        if self.blocks.len() > self.limit {
            let excess = self.blocks.len() - self.limit;
            self.blocks.drain(..excess);
            for removed_id in self.ids.drain(..excess) {
                self.fold_overrides.remove(&removed_id);
            }
            self.versions.drain(..excess);
        }
    }

    fn pop_last(&mut self) -> Option<Block> {
        let (block, id) = self.pop_last_with_id()?;
        self.fold_overrides.remove(&id);
        Some(block)
    }

    fn pop_last_with_id(&mut self) -> Option<(Block, BlockId)> {
        let block = self.blocks.pop()?;
        let id = self.ids.pop()?;
        self.versions.pop();
        Some((block, id))
    }

    fn bump_version(&mut self, index: usize) {
        if let Some(version) = self.versions.get_mut(index) {
            *version = version.wrapping_add(1);
        }
    }

    pub fn push_user(&mut self, text: String) {
        self.push(Block::User { text });
        self.scroll_to_bottom();
    }

    pub fn push_message(&mut self, text: String) {
        self.push(Block::Message {
            text,
            is_error: false,
        });
    }

    pub fn push_error(&mut self, text: String) {
        self.push(Block::Message {
            text,
            is_error: true,
        });
    }

    pub fn pop_last_user_if(&mut self, text: &str) {
        if matches!(self.blocks.last(), Some(Block::User { text: last }) if last == text) {
            self.pop_last();
        }
    }

    pub fn assistant_text_delta(&mut self, delta: &str) {
        if delta.is_empty() {
            return;
        }
        if let Some(Block::Streaming { text, .. }) = self.blocks.last_mut() {
            text.push_str(delta);
            let last = self.blocks.len() - 1;
            self.bump_version(last);
        } else {
            self.push(Block::Streaming {
                thinking: String::new(),
                text: delta.to_owned(),
            });
        }
    }

    pub fn assistant_thinking_delta(&mut self, delta: &str) {
        if delta.is_empty() {
            return;
        }
        if let Some(Block::Streaming { thinking, .. }) = self.blocks.last_mut() {
            thinking.push_str(delta);
            let last = self.blocks.len() - 1;
            self.bump_version(last);
        } else {
            self.push(Block::Streaming {
                thinking: delta.to_owned(),
                text: String::new(),
            });
        }
    }

    pub fn clear_streaming(&mut self) {
        if matches!(self.blocks.last(), Some(Block::Streaming { .. })) {
            self.pop_last();
        }
    }

    pub fn stop_unfinished_blocks(&mut self) -> bool {
        if self.finish_streaming(true) {
            return true;
        }
        let mut stopped = false;
        for index in (0..self.blocks.len()).rev() {
            let Some(Block::Tool {
                outcome, live_tail, ..
            }) = self.blocks.get_mut(index)
            else {
                break;
            };
            if outcome.is_none() {
                *outcome = Some(ToolOutcome::Interrupted);
                *live_tail = None;
                stopped = true;
                self.bump_version(index);
            } else {
                stopped |= *outcome == Some(ToolOutcome::Interrupted);
            }
        }
        stopped
    }

    fn finish_streaming(&mut self, interrupted: bool) -> bool {
        if !matches!(self.blocks.last(), Some(Block::Streaming { .. })) {
            return false;
        }
        let Some((Block::Streaming { thinking, text }, id)) = self.pop_last_with_id() else {
            return false;
        };
        let thinking = (!thinking.trim().is_empty()).then_some(thinking);
        if thinking.is_none() && text.trim().is_empty() {
            self.fold_overrides.remove(&id);
            return false;
        }
        self.push_with_id(
            Block::Assistant {
                thinking,
                text,
                interrupted,
            },
            id,
        );
        true
    }

    pub fn commit_assistant_message(&mut self, text: String) {
        let (thinking, preserved_id) =
            if matches!(self.blocks.last(), Some(Block::Streaming { .. })) {
                match self.pop_last_with_id() {
                    Some((Block::Streaming { thinking, .. }, id))
                        if !thinking.trim().is_empty() =>
                    {
                        (Some(thinking), Some(id))
                    }
                    Some((_, id)) => {
                        self.fold_overrides.remove(&id);
                        (None, None)
                    }
                    None => (None, None),
                }
            } else {
                (None, None)
            };
        let id = preserved_id.unwrap_or_else(next_block_id);
        self.push_with_id(
            Block::Assistant {
                thinking,
                text,
                interrupted: false,
            },
            id,
        );
    }

    pub fn tool_started(&mut self, call_id: &str, tool_name: &str, operation: &str) {
        self.finish_streaming(false);
        self.push(Block::Tool {
            call_id: call_id.to_owned(),
            tool_name: tool_name.to_owned(),
            operation: operation.to_owned(),
            outcome: None,
            duration_ms: None,
            output: None,
            output_file: None,
            live_tail: None,
            masked: false,
        });
    }

    pub fn tool_progress(&mut self, call_id: &str, tail: &str) {
        if let Some(index) = self.tool_index(call_id) {
            if let Some(Block::Tool { live_tail, .. }) = self.blocks.get_mut(index) {
                *live_tail = Some(tail.to_owned());
            }
            self.bump_version(index);
        }
    }

    pub fn tool_finished(
        &mut self,
        call_id: &str,
        outcome: ToolOutcome,
        duration_ms: u64,
        output: Option<String>,
        output_file: Option<String>,
    ) {
        if let Some(index) = self.tool_index(call_id) {
            if let Some(Block::Tool {
                outcome: slot_outcome,
                duration_ms: slot_duration,
                output: slot_output,
                output_file: slot_file,
                live_tail,
                ..
            }) = self.blocks.get_mut(index)
            {
                *slot_outcome = Some(outcome);
                *slot_duration = Some(duration_ms);
                *slot_output = output;
                *slot_file = output_file;
                *live_tail = None;
            }
            self.bump_version(index);
        }
    }

    pub fn plan_updated(&mut self, entries: Vec<PlanEntry>) {
        if let Some(index) = self
            .blocks
            .iter()
            .rposition(|block| matches!(block, Block::Plan { .. }))
        {
            if let Some(Block::Plan { entries: slot }) = self.blocks.get_mut(index) {
                *slot = entries;
            }
            self.bump_version(index);
        } else if !entries.is_empty() {
            self.push(Block::Plan { entries });
        }
    }

    pub fn scroll_up(&mut self, lines: usize) {
        if lines == 0 {
            return;
        }
        self.scroll_position = match self.scroll_position {
            ScrollPosition::FollowBottom => ScrollPosition::UnpinnedFromBottom(lines),
            ScrollPosition::UnpinnedFromBottom(offset) => {
                ScrollPosition::UnpinnedFromBottom(offset.saturating_add(lines))
            }
            ScrollPosition::PinnedTop(top_line) => {
                ScrollPosition::PinnedTop(top_line.saturating_sub(lines))
            }
        };
    }

    pub fn scroll_down(&mut self, lines: usize) {
        if lines == 0 {
            return;
        }
        self.scroll_position = match self.scroll_position {
            ScrollPosition::FollowBottom => ScrollPosition::FollowBottom,
            ScrollPosition::UnpinnedFromBottom(offset) => {
                if lines >= offset {
                    ScrollPosition::FollowBottom
                } else {
                    ScrollPosition::UnpinnedFromBottom(offset - lines)
                }
            }
            ScrollPosition::PinnedTop(top_line) => {
                ScrollPosition::PinnedTop(top_line.saturating_add(lines))
            }
        };
    }

    pub fn scroll_to_bottom(&mut self) {
        self.scroll_position = ScrollPosition::FollowBottom;
    }

    pub fn following_bottom(&self) -> bool {
        matches!(self.scroll_position, ScrollPosition::FollowBottom)
    }

    pub fn set_scroll_top(&mut self, top_line: usize, max_top: usize) {
        self.scroll_position = if top_line >= max_top {
            ScrollPosition::FollowBottom
        } else {
            ScrollPosition::PinnedTop(top_line)
        };
    }

    pub fn toggle_block_fold(&mut self, index: usize) {
        let Some(&id) = self.ids.get(index) else {
            return;
        };
        if !self.fold_overrides.remove(&id) {
            self.fold_overrides.insert(id);
        }
    }

    pub fn is_block_brief(&self, index: usize, global_brief: bool) -> bool {
        let Some(&id) = self.ids.get(index) else {
            return global_brief;
        };
        global_brief ^ self.fold_overrides.contains(&id)
    }

    pub fn resolve_scroll(&self, total_lines: usize, viewport: usize) -> (usize, usize) {
        let max_top = total_lines.saturating_sub(viewport);
        match self.scroll_position {
            ScrollPosition::FollowBottom => (max_top, 0),
            ScrollPosition::UnpinnedFromBottom(offset) => {
                let start = max_top.saturating_sub(offset);
                (start, max_top.saturating_sub(start))
            }
            ScrollPosition::PinnedTop(top_line) => {
                let start = top_line.min(max_top);
                (start, max_top.saturating_sub(start))
            }
        }
    }

    pub fn sync_scroll(&mut self, total_lines: usize, viewport: usize) {
        let max_top = total_lines.saturating_sub(viewport);
        match self.scroll_position {
            ScrollPosition::FollowBottom => {}
            ScrollPosition::UnpinnedFromBottom(offset) => {
                let start = max_top.saturating_sub(offset);
                self.scroll_position = if start >= max_top {
                    ScrollPosition::FollowBottom
                } else {
                    ScrollPosition::PinnedTop(start)
                };
            }
            ScrollPosition::PinnedTop(top_line) => {
                if top_line >= max_top {
                    self.scroll_position = ScrollPosition::FollowBottom;
                }
            }
        }
    }

    pub fn last_assistant_text(&self) -> Option<&str> {
        self.blocks.iter().rev().find_map(|block| match block {
            Block::Assistant { text, .. } if !text.is_empty() => Some(text.as_str()),
            _ => None,
        })
    }

    fn tool_index(&self, call_id: &str) -> Option<usize> {
        self.blocks
            .iter()
            .rposition(|block| block.tool_call_id() == Some(call_id))
    }
}
