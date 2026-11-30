use std::collections::HashSet;

use lh_core::PlanEntry;

use super::block::{Block, SystemVisibility, ToolStatus};

pub const DEFAULT_BLOCK_LIMIT: usize = 2000;

#[derive(Clone, Debug)]
pub struct Transcript {
    blocks: Vec<Block>,
    limit: usize,
    scroll_offset: usize,
    fold_overrides: HashSet<usize>,
}

impl Transcript {
    pub fn new(limit: usize) -> Self {
        Self {
            blocks: Vec::new(),
            limit,
            scroll_offset: 0,
            fold_overrides: HashSet::new(),
        }
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    pub fn push(&mut self, block: Block) {
        self.blocks.push(block);
        if self.blocks.len() > self.limit {
            let excess = self.blocks.len() - self.limit;
            self.blocks.drain(..excess);
        }
    }

    pub fn push_user(&mut self, text: String) {
        self.push(Block::User { text });
        self.scroll_offset = 0;
    }

    pub fn push_local_system(&mut self, text: String) {
        self.push(Block::System {
            text,
            visibility: SystemVisibility::LocalNotSent,
        });
    }

    pub fn push_model_system(&mut self, text: String) {
        self.push(Block::System {
            text,
            visibility: SystemVisibility::SentToModel,
        });
    }

    pub fn push_compaction_divider(&mut self, text: String) {
        self.push(Block::System {
            text,
            visibility: SystemVisibility::CompactionDivider,
        });
    }

    pub fn pop_last_user_if(&mut self, text: &str) {
        if matches!(self.blocks.last(), Some(Block::User { text: last }) if last == text) {
            self.blocks.pop();
        }
    }

    pub fn assistant_text_delta(&mut self, delta: &str) {
        if delta.is_empty() {
            return;
        }
        if let Some(Block::Streaming { text, .. }) = self.blocks.last_mut() {
            text.push_str(delta);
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
        } else {
            self.push(Block::Streaming {
                thinking: delta.to_owned(),
                text: String::new(),
            });
        }
    }

    pub fn clear_streaming(&mut self) {
        if matches!(self.blocks.last(), Some(Block::Streaming { .. })) {
            self.blocks.pop();
        }
    }

    pub fn flush_streaming_before_tool(&mut self) {
        if let Some(Block::Streaming { thinking, text }) = self.blocks.last().cloned() {
            self.blocks.pop();
            if !thinking.trim().is_empty() || !text.trim().is_empty() {
                let kept_thinking = (!thinking.trim().is_empty()).then_some(thinking);
                self.push(Block::Assistant {
                    thinking: kept_thinking,
                    text,
                });
            }
        }
    }

    pub fn commit_assistant_message(&mut self, text: String) {
        let thinking = match self.blocks.last() {
            Some(Block::Streaming { thinking, .. }) if !thinking.trim().is_empty() => {
                Some(thinking.clone())
            }
            _ => None,
        };
        self.clear_streaming();
        self.push(Block::Assistant { thinking, text });
    }

    pub fn tool_started(&mut self, call_id: &str, tool_name: &str, operation: &str) {
        self.flush_streaming_before_tool();
        self.push(Block::Tool {
            call_id: call_id.to_owned(),
            tool_name: tool_name.to_owned(),
            operation: operation.to_owned(),
            status: ToolStatus::Running,
            duration_ms: 0,
            output: None,
            output_file: None,
            live_tail: None,
            masked: false,
        });
    }

    pub fn tool_progress(&mut self, call_id: &str, tail: &str) {
        if let Some(Block::Tool { live_tail, .. }) = self.tool_mut(call_id) {
            *live_tail = Some(tail.to_owned());
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn tool_finished(
        &mut self,
        call_id: &str,
        status: ToolStatus,
        duration_ms: u64,
        output: Option<String>,
        output_file: Option<String>,
    ) {
        if let Some(Block::Tool {
            status: slot_status,
            duration_ms: slot_duration,
            output: slot_output,
            output_file: slot_file,
            live_tail,
            ..
        }) = self.tool_mut(call_id)
        {
            *slot_status = status;
            *slot_duration = duration_ms;
            *slot_output = output;
            *slot_file = output_file;
            *live_tail = None;
        }
    }

    pub fn plan_updated(&mut self, entries: Vec<PlanEntry>) {
        if let Some(Block::Plan { entries: slot }) = self
            .blocks
            .iter_mut()
            .rev()
            .find(|block| matches!(block, Block::Plan { .. }))
        {
            *slot = entries;
        } else if !entries.is_empty() {
            self.push(Block::Plan { entries });
        }
    }

    pub fn scroll_up(&mut self, lines: usize) {
        self.scroll_offset = self.scroll_offset.saturating_add(lines);
    }

    pub fn scroll_down(&mut self, lines: usize) {
        self.scroll_offset = self.scroll_offset.saturating_sub(lines);
    }

    pub fn scroll_to_bottom(&mut self) {
        self.scroll_offset = 0;
    }

    pub fn set_scroll_offset(&mut self, offset: usize) {
        self.scroll_offset = offset;
    }

    pub fn toggle_block_fold(&mut self, index: usize) {
        if !self.fold_overrides.remove(&index) {
            self.fold_overrides.insert(index);
        }
    }

    pub fn is_block_brief(&self, index: usize, global_brief: bool) -> bool {
        global_brief ^ self.fold_overrides.contains(&index)
    }

    pub fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    pub fn clamp_scroll(&mut self, total_lines: usize, viewport: usize) {
        let maximum = total_lines.saturating_sub(viewport);
        if self.scroll_offset > maximum {
            self.scroll_offset = maximum;
        }
    }

    pub fn last_assistant_text(&self) -> Option<&str> {
        self.blocks.iter().rev().find_map(|block| match block {
            Block::Assistant { text, .. } if !text.is_empty() => Some(text.as_str()),
            _ => None,
        })
    }

    fn tool_mut(&mut self, call_id: &str) -> Option<&mut Block> {
        self.blocks
            .iter_mut()
            .rev()
            .find(|block| block.tool_call_id() == Some(call_id))
    }
}
