mod chat_completions;
mod chat_messages;
mod chat_reasoning;
mod error_text;
mod format;
mod gemini;
mod messages;
mod responses;
mod stream_driver;

pub(crate) use chat_completions::ChatCompletions;
pub(crate) use error_text::error_text;
pub(crate) use format::{StreamDecoder, WireFormat};
pub(crate) use gemini::Gemini;
pub(crate) use messages::{Messages, lower_output_limit};
pub(crate) use responses::Responses;

pub(crate) use format::selected_level;
pub(crate) use stream_driver::drive_stream;

pub(crate) const RESPONSES: &str = "responses";
pub(crate) const CHAT_COMPLETIONS: &str = chat_reasoning::NAME;

pub(crate) fn resolve(name: &str) -> Option<Box<dyn WireFormat>> {
    match name {
        CHAT_COMPLETIONS => Some(Box::new(ChatCompletions)),
        RESPONSES => Some(Box::new(Responses)),
        "messages" => Some(Box::new(Messages)),
        "gemini" => Some(Box::new(Gemini)),
        _ => None,
    }
}
