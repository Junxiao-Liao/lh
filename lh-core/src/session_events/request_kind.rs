#[derive(Clone, Copy, Debug, PartialEq, Eq, toasty::Embed)]
pub enum RequestKind {
    Turn,
    Side,
    Summary,
    Child,
    Research,
}

impl RequestKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Turn => "turn",
            Self::Side => "side",
            Self::Summary => "summary",
            Self::Child => "child",
            Self::Research => "research",
        }
    }
}
