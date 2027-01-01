use serde::{Deserialize, Serialize};

use super::error::EntryTreeError;
use super::types::{EntryKind, MessageEntry};
use super::ultracode_text::strip_ultracode_words;
use crate::prompts::prompt_text;

const ULTRACODE: &str = include_str!("../../prompts/sections/ultracode.md");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserMessage {
    pub text: String,
    pub ultracode: bool,
}

impl From<String> for UserMessage {
    fn from(text: String) -> Self {
        Self {
            text,
            ultracode: false,
        }
    }
}

impl From<&str> for UserMessage {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum StoredText {
    Plain(String),
    User(UserMessage),
}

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

pub(crate) fn user_message_payload(message: &UserMessage) -> Result<String, EntryTreeError> {
    if message.ultracode {
        serde_json::to_string(message).map_err(|source| EntryTreeError::PayloadEncode { source })
    } else {
        text_payload(&message.text)
    }
}

pub(crate) fn entry_text(entry: &MessageEntry) -> Result<String, EntryTreeError> {
    stored_message(entry).map(|message| message.text)
}

pub(crate) fn entry_text_for_model(entry: &MessageEntry) -> Result<String, EntryTreeError> {
    stored_message(entry).map(|message| {
        if message.ultracode {
            with_ultracode_instruction(&strip_ultracode_words(&message.text))
        } else {
            message.text
        }
    })
}

pub(crate) fn with_ultracode_instruction(text: &str) -> String {
    let instruction = prompt_text(ULTRACODE);
    if text.is_empty() {
        instruction.to_owned()
    } else {
        format!("{text}\n\n{instruction}")
    }
}

pub(crate) fn is_ultracode_message(entry: &MessageEntry) -> bool {
    entry.kind == EntryKind::UserMessage
        && stored_message(entry).is_ok_and(|message| message.ultracode)
}

fn stored_message(entry: &MessageEntry) -> Result<UserMessage, EntryTreeError> {
    serde_json::from_str(&entry.payload)
        .map(|stored| match stored {
            StoredText::Plain(text) => text.into(),
            StoredText::User(message) => message,
        })
        .map_err(|_| EntryTreeError::InvalidTranscript {
            ordinal: entry.ordinal,
        })
}
