use std::num::NonZeroU16;

use crate::session_store::{EntryKind, MessageEntry, SessionStore, TimestampMs};

use super::{error::RunnerError, text_payload::entry_text};

pub const TITLE_LIMIT: usize = 100;

fn page() -> NonZeroU16 {
    NonZeroU16::new(200).unwrap_or(NonZeroU16::MIN)
}

pub fn derived_title(text: &str) -> String {
    text.chars().take(TITLE_LIMIT).collect()
}

pub async fn first_user_entry(store: &SessionStore) -> Result<Option<MessageEntry>, RunnerError> {
    let mut after = None;
    loop {
        let entries = store.entries_after(after, page()).await?;
        if entries.is_empty() {
            return Ok(None);
        }
        if let Some(entry) = entries
            .iter()
            .find(|entry| entry.kind == EntryKind::UserMessage)
        {
            return Ok(Some(entry.clone()));
        }
        after = Some(entries[entries.len() - 1].ordinal);
    }
}

pub async fn ensure_title(store: &mut SessionStore, now: TimestampMs) -> Result<(), RunnerError> {
    if store.metadata().await?.title.is_some() {
        return Ok(());
    }
    if let Some(entry) = first_user_entry(store).await? {
        let title = derived_title(entry_text(&entry)?);
        store.set_title(&title, now).await?;
    }
    Ok(())
}
