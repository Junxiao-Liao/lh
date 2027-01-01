use std::{
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
};

use lh_core::api::session::{MaskPlan, PlanEntry, ToolOutcome};

use super::block::{Block, BlockId};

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
    scroll_position: ScrollPosition,
    fold_overrides: HashSet<BlockId>,
}

impl Default for Transcript {
    fn default() -> Self {
        Self::new()
    }
}

impl Transcript {
    pub fn new() -> Self {
        Self {
            blocks: Vec::new(),
            ids: Vec::new(),
            versions: Vec::new(),
            scroll_position: ScrollPosition::FollowBottom,
            fold_overrides: HashSet::new(),
        }
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn block_ids(&self) -> &[BlockId] {
        &self.ids
    }

    pub fn block_meta(&self, index: usize) -> Option<(BlockId, u64)> {
        Some((*self.ids.get(index)?, *self.versions.get(index)?))
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    pub fn push(&mut self, block: Block) {
        self.blocks.push(block);
        self.ids.push(next_block_id());
        self.versions.push(0);
    }

    pub fn reconcile_blocks(&mut self, next_blocks: Vec<Block>) {
        let shared = self.blocks.len().min(next_blocks.len());
        let mut next = next_blocks.into_iter();
        for index in 0..shared {
            let Some(block) = next.next() else {
                break;
            };
            if self.blocks.get(index) != Some(&block) {
                if let Some(slot) = self.blocks.get_mut(index) {
                    *slot = block;
                }
                self.bump_version(index);
            }
        }
        if self.blocks.len() > shared {
            for id in self.ids.drain(shared..) {
                self.fold_overrides.remove(&id);
            }
            self.blocks.truncate(shared);
            self.versions.truncate(shared);
        } else {
            for block in next {
                self.push(block);
            }
        }
    }

    fn remove(&mut self, index: usize) {
        self.blocks.remove(index);
        self.versions.remove(index);
        let id = self.ids.remove(index);
        self.fold_overrides.remove(&id);
    }

    fn streaming_index(&self) -> Option<usize> {
        self.blocks
            .iter()
            .rposition(|block| matches!(block, Block::Streaming { .. }))
    }

    fn bump_version(&mut self, index: usize) {
        if let Some(version) = self.versions.get_mut(index) {
            *version = version.wrapping_add(1);
        }
    }

    pub fn push_user(&mut self, text: String, ultracode: bool) {
        self.push(Block::User { text, ultracode });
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
        if matches!(self.blocks.last(), Some(Block::User { text: last, .. }) if last == text) {
            self.remove(self.blocks.len() - 1);
        }
    }

    pub fn assistant_text_delta(&mut self, delta: &str) {
        self.extend_streaming("", delta);
    }

    pub fn assistant_thinking_delta(&mut self, delta: &str) {
        self.extend_streaming(delta, "");
    }

    fn extend_streaming(&mut self, thinking_delta: &str, text_delta: &str) {
        if thinking_delta.is_empty() && text_delta.is_empty() {
            return;
        }
        let index = self.streaming_index().unwrap_or_else(|| {
            self.push(Block::Streaming {
                thinking: String::new(),
                text: String::new(),
            });
            self.blocks.len() - 1
        });
        if let Some(Block::Streaming { thinking, text }) = self.blocks.get_mut(index) {
            thinking.push_str(thinking_delta);
            text.push_str(text_delta);
        }
        self.bump_version(index);
    }

    pub fn clear_streaming(&mut self) {
        if let Some(index) = self.streaming_index() {
            self.remove(index);
        }
    }

    pub fn stop_unfinished_blocks(&mut self) -> bool {
        if self.finish_streaming(None, true) {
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

    pub fn commit_assistant_message(&mut self, text: String) {
        if self.streaming_index().is_some() {
            self.finish_streaming(Some(text), false);
        } else {
            self.push(Block::Assistant {
                thinking: None,
                text,
                interrupted: false,
            });
        }
    }

    fn finish_streaming(&mut self, final_text: Option<String>, interrupted: bool) -> bool {
        let Some(index) = self.streaming_index() else {
            return false;
        };
        let Some(Block::Streaming { thinking, text }) = self.blocks.get_mut(index) else {
            return false;
        };
        let thinking =
            Some(std::mem::take(thinking)).filter(|thinking| !thinking.trim().is_empty());
        let text = final_text.unwrap_or_else(|| std::mem::take(text));
        if thinking.is_none() && text.trim().is_empty() {
            self.remove(index);
            return false;
        }
        if let Some(slot) = self.blocks.get_mut(index) {
            *slot = Block::Assistant {
                thinking,
                text,
                interrupted,
            };
        }
        self.bump_version(index);
        true
    }

    pub fn tool_started(&mut self, call_id: &str, tool_name: &str, operation: &str) {
        self.finish_streaming(None, false);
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

    pub fn mark_masked_outputs(&mut self, mask: &MaskPlan) {
        for index in 0..self.blocks.len() {
            if let Some(Block::Tool {
                call_id, masked, ..
            }) = self.blocks.get_mut(index)
                && *masked != mask.contains(call_id)
            {
                *masked = !*masked;
                self.bump_version(index);
            }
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
