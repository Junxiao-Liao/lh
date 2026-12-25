use serde::{Deserialize, Serialize};

use super::error::EntryTreeError;
use super::types::MessageEntry;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartialAssistantPayload {
    pub text: String,
    #[serde(default)]
    pub thinking: String,
}

pub(crate) fn text_payload(text: &str) -> Result<String, EntryTreeError> {
    serde_json::to_string(text).map_err(|source| EntryTreeError::PayloadEncode { source })
}

pub(crate) fn partial_assistant_payload(
    payload: &PartialAssistantPayload,
) -> Result<String, EntryTreeError> {
    serde_json::to_string(payload).map_err(|source| EntryTreeError::PayloadEncode { source })
}

pub fn payload_partial_assistant(
    payload: &str,
) -> Result<PartialAssistantPayload, serde_json::Error> {
    serde_json::from_str::<PartialAssistantPayload>(payload)
}

pub(crate) fn entry_text(entry: &MessageEntry) -> Result<String, EntryTreeError> {
    serde_json::from_str::<String>(&entry.payload).map_err(|_| EntryTreeError::InvalidTranscript {
        ordinal: entry.ordinal,
    })
}
