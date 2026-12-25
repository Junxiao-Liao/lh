use std::time::Duration;

use tokio::time::Instant;

use crate::{
    entry_tree::{EntryKind, EntryOrdinal, PartialAssistantPayload, partial_assistant_payload},
    store::TimestampMs,
};

pub(super) const PARTIAL_FLUSH_INTERVAL: Duration = Duration::from_secs(1);
pub(super) const PARTIAL_FLUSH_BYTES: usize = 4 * 1024;

pub(super) struct DraftState {
    pub(super) ordinal: Option<EntryOrdinal>,
    pub(super) text: String,
    pub(super) thinking: String,
    pub(super) last_flushed_len: usize,
    pub(super) last_flush: Instant,
}

impl DraftState {
    pub(super) fn new() -> Self {
        Self {
            ordinal: None,
            text: String::new(),
            thinking: String::new(),
            last_flushed_len: 0,
            last_flush: Instant::now(),
        }
    }

    pub(super) fn restart(&mut self) {
        self.text.clear();
        self.thinking.clear();
        self.last_flushed_len = 0;
    }

    pub(super) fn total_len(&self) -> usize {
        self.text.len().saturating_add(self.thinking.len())
    }

    pub(super) fn has_content(&self) -> bool {
        !self.text.trim().is_empty() || !self.thinking.trim().is_empty()
    }

    pub(super) fn is_dirty(&self) -> bool {
        self.total_len() > self.last_flushed_len
    }

    pub(super) async fn flush(
        &mut self,
        entry_tree: &crate::entry_tree::EntryTree,
        now: TimestampMs,
    ) {
        if !self.has_content() || !self.is_dirty() {
            return;
        }
        let payload = PartialAssistantPayload {
            text: self.text.clone(),
            thinking: self.thinking.clone(),
        };
        let Ok(encoded) = partial_assistant_payload(&payload) else {
            return;
        };
        let saved = match self.ordinal {
            Some(ordinal) => entry_tree
                .update_draft(ordinal, &encoded, now)
                .await
                .unwrap_or(false),
            None => match entry_tree
                .append(EntryKind::PartialAssistant, &encoded, now)
                .await
            {
                Ok(entry) => {
                    self.ordinal = Some(entry.ordinal);
                    true
                }
                Err(_) => false,
            },
        };
        if saved {
            self.last_flushed_len = self.total_len();
            self.last_flush = Instant::now();
        }
    }
}
