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

pub(crate) use format::{classify_status, retry_after_in_body, selected_level};
pub(crate) use stream_driver::drive_stream;

pub(crate) fn resolve(name: &str) -> Option<Box<dyn WireFormat>> {
    match name {
        "chat-completions" => Some(Box::new(ChatCompletions)),
        "responses" => Some(Box::new(Responses)),
        "messages" => Some(Box::new(Messages)),
        "gemini" => Some(Box::new(Gemini)),
        _ => None,
    }
}
