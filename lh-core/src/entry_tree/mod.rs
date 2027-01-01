mod draft;
mod error;
mod leaf;
mod orm;
mod payload;
mod prompt_title;
mod store;
mod strings;
mod types;
mod ultracode_text;

pub use error::EntryTreeError;
pub use payload::{PartialAssistantPayload, UserMessage, payload_partial_assistant};
pub(crate) use payload::{
    entry_text, entry_text_for_model, is_ultracode_message, partial_assistant_payload,
    text_payload, user_message_payload, with_ultracode_instruction,
};
pub(crate) use prompt_title::title_of_prompt;
pub(crate) use store::EntryTree;
pub use types::{EntryKind, EntryOrdinal, MessageEntry};
pub use ultracode_text::ultracode_words;

pub(crate) use leaf::create_in_tx;
pub(crate) use orm::register;
pub(crate) use store::append_in_tx;
