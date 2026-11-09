/// The stored permission-mode values. `yolo` is offered only by the bundled
/// release; the slim release resolves a stored `yolo` to `auto` when the mode
/// transforms arrive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ApprovalMode {
    #[default]
    Manual,
    AllowEdits,
    Auto,
    Yolo,
}

impl ApprovalMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::AllowEdits => "allow_edits",
            Self::Auto => "auto",
            Self::Yolo => "yolo",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "manual" => Some(Self::Manual),
            "allow_edits" => Some(Self::AllowEdits),
            "auto" => Some(Self::Auto),
            "yolo" => Some(Self::Yolo),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_round_trips_through_its_stored_name() {
        for mode in [
            ApprovalMode::Manual,
            ApprovalMode::AllowEdits,
            ApprovalMode::Auto,
            ApprovalMode::Yolo,
        ] {
            assert_eq!(ApprovalMode::parse(mode.as_str()), Some(mode));
        }
        assert_eq!(ApprovalMode::parse("turbo"), None);
    }
}
