use rust_i18n::t;

use crate::configuration::{Configuration, ConfigurationKey, KeyEntry};

use super::strings::INVALID_MODE;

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

/// The `approval.mode` configuration key, defined beside the mode values it
/// parses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApprovalModeKey;

impl ConfigurationKey for ApprovalModeKey {
    const NAME: &'static str = "approval.mode";
    type Value = ApprovalMode;
    fn parse(text: &str) -> Option<ApprovalMode> {
        ApprovalMode::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("manual")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_MODE, value = value).to_string()
    }
}

impl ApprovalModeKey {
    pub fn resolve(configuration: &Configuration) -> ApprovalMode {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ApprovalMode::parse)
            .unwrap_or_default()
    }
}

pub fn config_keys() -> Vec<KeyEntry> {
    vec![KeyEntry::of::<ApprovalModeKey>()]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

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

    #[test]
    fn an_invalid_mode_renders_the_previous_message_text() {
        assert_eq!(
            ApprovalModeKey::invalid_message("turbo"),
            "invalid permission mode turbo: expected manual, allow_edits, auto or yolo"
        );
    }
}
