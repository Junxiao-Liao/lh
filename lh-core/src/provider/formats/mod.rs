mod chat_completions;
mod format;
mod messages;
mod responses;

pub use chat_completions::ChatCompletions;
pub use format::WireFormat;
pub use messages::Messages;
pub use responses::Responses;

pub(crate) use format::classify_status;

/// Resolves a turn wire format by name. An unknown name returns `None` so the
/// caller can fail by name without disabling other providers.
pub fn resolve(name: &str) -> Option<Box<dyn WireFormat>> {
    match name {
        "chat-completions" => Some(Box::new(ChatCompletions)),
        "responses" => Some(Box::new(Responses)),
        "messages" => Some(Box::new(Messages)),
        _ => None,
    }
}
