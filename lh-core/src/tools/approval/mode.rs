use rust_i18n::t;

use crate::configuration::{Configuration, ConfigurationKey, KeyEntry};

use super::strings::INVALID_MODE;

/// The stored permission-mode values. `more_auto` is offered only by the
/// bundled release; the slim release resolves a stored `more_auto` to `auto`.
/// `yolo` exists in both releases and checks nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ApprovalMode {
    #[default]
    Manual,
    AllowEdits,
    Auto,
    MoreAuto,
    Yolo,
}

impl ApprovalMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::AllowEdits => "allow_edits",
            Self::Auto => "auto",
            Self::MoreAuto => "more_auto",
            Self::Yolo => "yolo",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "manual" => Some(Self::Manual),
            "allow_edits" => Some(Self::AllowEdits),
            "auto" => Some(Self::Auto),
            "more_auto" => Some(Self::MoreAuto),
            "yolo" => Some(Self::Yolo),
            _ => None,
        }
    }

    /// The mode a release variant actually runs: without a sandbox there is
    /// no guest boundary to trust, so `more_auto` resolves to `auto`.
    pub fn resolved_for_variant(self, sandbox_available: bool) -> Self {
        match self {
            Self::MoreAuto if !sandbox_available => Self::Auto,
            other => other,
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
            ApprovalMode::MoreAuto,
            ApprovalMode::Yolo,
        ] {
            assert_eq!(ApprovalMode::parse(mode.as_str()), Some(mode));
        }
        assert_eq!(ApprovalMode::parse("turbo"), None);
    }

    #[test]
    fn a_stored_more_auto_resolves_to_auto_without_a_sandbox() {
        assert_eq!(
            ApprovalMode::MoreAuto.resolved_for_variant(false),
            ApprovalMode::Auto
        );
        assert_eq!(
            ApprovalMode::MoreAuto.resolved_for_variant(true),
            ApprovalMode::MoreAuto
        );
        assert_eq!(
            ApprovalMode::Manual.resolved_for_variant(false),
            ApprovalMode::Manual
        );
    }

    #[test]
    fn yolo_resolves_unchanged_in_both_variants() {
        assert_eq!(
            ApprovalMode::Yolo.resolved_for_variant(false),
            ApprovalMode::Yolo
        );
        assert_eq!(
            ApprovalMode::Yolo.resolved_for_variant(true),
            ApprovalMode::Yolo
        );
    }

    #[test]
    fn an_invalid_mode_renders_the_previous_message_text() {
        assert_eq!(
            ApprovalModeKey::invalid_message("turbo"),
            "invalid permission mode turbo: expected manual, allow_edits, auto, more_auto or yolo"
        );
    }
}
