mod chat_completions;
mod chat_messages;
mod chat_reasoning;
mod format;
mod gemini;
mod messages;
mod responses;
mod stream_driver;

pub use chat_completions::ChatCompletions;
pub use format::{StreamDecoder, WireFormat};
pub use gemini::Gemini;
pub use messages::Messages;
pub use responses::Responses;

pub(crate) use format::{classify_status, selected_level};
pub(crate) use stream_driver::drive_stream;

pub fn resolve(name: &str) -> Option<Box<dyn WireFormat>> {
    match name {
        "chat-completions" => Some(Box::new(ChatCompletions)),
        "responses" => Some(Box::new(Responses)),
        "messages" => Some(Box::new(Messages)),
        "gemini" => Some(Box::new(Gemini)),
        _ => None,
    }
}
