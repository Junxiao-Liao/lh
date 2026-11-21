use super::error::EntryTreeError;
use super::types::MessageEntry;

pub fn text_payload(text: &str) -> Result<String, EntryTreeError> {
    serde_json::to_string(text).map_err(|source| EntryTreeError::PayloadEncode { source })
}

pub fn payload_text(payload: &str) -> Result<&str, EntryTreeError> {
    serde_json::from_str(payload).map_err(|source| EntryTreeError::PayloadEncode { source })
}

pub fn entry_text(entry: &MessageEntry) -> Result<String, EntryTreeError> {
    serde_json::from_str::<String>(&entry.payload).map_err(|_| EntryTreeError::InvalidTranscript {
        ordinal: entry.ordinal,
    })
}
