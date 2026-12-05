#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WireProtocol {
    Auto,
    ChatCompletions,
    Responses,
    Messages,
    Gemini,
}

impl WireProtocol {
    pub const ALL: &'static [WireProtocol] = &[
        Self::Auto,
        Self::ChatCompletions,
        Self::Responses,
        Self::Messages,
        Self::Gemini,
    ];

    pub const EXPLICIT: &'static [WireProtocol] = &[
        Self::ChatCompletions,
        Self::Responses,
        Self::Messages,
        Self::Gemini,
    ];

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "auto" => Some(Self::Auto),
            "chat-completions" => Some(Self::ChatCompletions),
            "responses" => Some(Self::Responses),
            "messages" => Some(Self::Messages),
            "gemini" => Some(Self::Gemini),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::ChatCompletions => "chat-completions",
            Self::Responses => "responses",
            Self::Messages => "messages",
            Self::Gemini => "gemini",
        }
    }

    pub fn explicit_format_name(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            Self::ChatCompletions => Some("chat-completions"),
            Self::Responses => Some("responses"),
            Self::Messages => Some("messages"),
            Self::Gemini => Some("gemini"),
        }
    }
}
