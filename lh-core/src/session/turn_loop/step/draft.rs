use std::time::Duration;

use tokio::time::Instant;

use crate::{
    entry_tree::{
        EntryKind, EntryOrdinal, EntryTree, PartialAssistantPayload, partial_assistant_payload,
    },
    store::TimestampMs,
    tools::tasks::current_timestamp,
};

pub(super) const SHORTEST_SAVE_INTERVAL: Duration = Duration::from_secs(1);
const SMALLEST_EARLY_SAVE_BYTES: usize = 4 * 1024;
const EARLY_SAVE_GROWTH_DIVISOR: usize = 4;
const SAVED_BYTES_PER_SECOND: f64 = 16.0 * 1024.0;

pub(super) struct DraftState {
    pub(super) ordinal: Option<EntryOrdinal>,
    pub(super) text: String,
    pub(super) thinking: String,
    saved_len: usize,
    saved_at: Instant,
}

impl DraftState {
    pub(super) fn new() -> Self {
        Self {
            ordinal: None,
            text: String::new(),
            thinking: String::new(),
            saved_len: 0,
            saved_at: Instant::now(),
        }
    }

    pub(super) fn restart(&mut self) {
        self.text.clear();
        self.thinking.clear();
        self.saved_len = 0;
    }

    fn total_len(&self) -> usize {
        self.text.len().saturating_add(self.thinking.len())
    }

    fn unsaved_len(&self) -> usize {
        self.total_len().saturating_sub(self.saved_len)
    }

    fn has_content(&self) -> bool {
        !self.text.trim().is_empty() || !self.thinking.trim().is_empty()
    }

    fn is_save_due(&self) -> bool {
        let early_save_len =
            SMALLEST_EARLY_SAVE_BYTES.max(self.saved_len / EARLY_SAVE_GROWTH_DIVISOR);
        let save_interval = SHORTEST_SAVE_INTERVAL.max(Duration::from_secs_f64(
            self.total_len() as f64 / SAVED_BYTES_PER_SECOND,
        ));
        self.unsaved_len() >= early_save_len || self.saved_at.elapsed() >= save_interval
    }

    pub(super) async fn save_when_due(&mut self, entry_tree: &EntryTree) {
        if self.is_save_due() {
            self.save(entry_tree, current_timestamp()).await;
        }
    }

    pub(super) async fn save(&mut self, entry_tree: &EntryTree, now: TimestampMs) {
        if !self.has_content() || self.unsaved_len() == 0 {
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
            self.saved_len = self.total_len();
            self.saved_at = Instant::now();
        }
    }
}
