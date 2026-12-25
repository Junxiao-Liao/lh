#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ToolRole {
    #[default]
    General,
    WebSearch,
    WebFetch,
}

impl ToolRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::WebSearch => "web_search",
            Self::WebFetch => "web_fetch",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "general" => Some(Self::General),
            "web_search" | "web-search" => Some(Self::WebSearch),
            "web_fetch" | "web-fetch" => Some(Self::WebFetch),
            _ => None,
        }
    }
}
