use crate::session_store::MessageEntry;

use super::error::RunnerError;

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
