use std::num::NonZeroU16;

use crate::{
    provider::{ModelMessage, ModelRequest, Role},
    session_store::{EntryKind, EntryOrdinal, MessageEntry, SessionStore},
};

use super::error::RunnerError;

pub const TITLE_LIMIT: usize = 100;

pub fn page() -> NonZeroU16 {
    NonZeroU16::new(200).unwrap_or(NonZeroU16::MIN)
}

pub fn text_payload(text: &str) -> Result<String, RunnerError> {
    serde_json::to_string(text).map_err(|source| RunnerError::PayloadEncode { source })
}

pub fn payload_text(payload: &str) -> Result<&str, RunnerError> {
    serde_json::from_str(payload).map_err(|source| RunnerError::PayloadEncode { source })
}

pub fn entry_text(entry: &MessageEntry) -> Result<&str, RunnerError> {
    serde_json::from_str(&entry.payload).map_err(|_| RunnerError::InvalidTranscript {
        ordinal: entry.ordinal,
    })
}

pub fn derived_title(text: &str) -> String {
    text.chars().take(TITLE_LIMIT).collect()
}

pub fn first_user_entry(store: &SessionStore) -> Result<Option<MessageEntry>, RunnerError> {
    let mut after = None;
    loop {
        let page = store.entries_after(after, page())?;
        if page.is_empty() {
            return Ok(None);
        }
        if let Some(entry) = page
            .iter()
            .find(|entry| entry.kind == EntryKind::UserMessage)
        {
            return Ok(Some(entry.clone()));
        }
        after = Some(page[page.len() - 1].ordinal);
    }
}

pub fn chain_root(store: &SessionStore, leaf: EntryOrdinal) -> Result<EntryOrdinal, RunnerError> {
    let mut current = leaf;
    loop {
        let entry = store
            .entry(current)?
            .ok_or(RunnerError::InvalidTranscript { ordinal: current })?;
        match entry.parent {
            Some(parent) => current = parent,
            None => return Ok(current),
        }
    }
}

pub fn model_request(
    store: &SessionStore,
    leaf: EntryOrdinal,
    start: EntryOrdinal,
) -> Result<ModelRequest, RunnerError> {
    let mut messages = Vec::new();
    let mut current = Some(leaf);
    while let Some(ordinal) = current {
        if ordinal < start {
            break;
        }
        let entry = store
            .entry(ordinal)?
            .ok_or(RunnerError::InvalidTranscript { ordinal })?;
        current = entry.parent;
        match entry.kind {
            EntryKind::UserMessage => messages.push(ModelMessage {
                role: Role::User,
                text: entry_text(&entry)?.to_owned(),
            }),
            EntryKind::AssistantMessage => messages.push(ModelMessage {
                role: Role::Assistant,
                text: entry_text(&entry)?.to_owned(),
            }),
            _ => {}
        }
    }
    messages.reverse();
    Ok(ModelRequest { messages })
}
