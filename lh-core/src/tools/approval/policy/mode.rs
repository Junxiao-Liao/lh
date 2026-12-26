use rust_i18n::t;

use crate::configuration::{Configuration, ConfigurationKey, KeyEntry};

use crate::tools::approval::strings::INVALID_MODE;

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
    pub const fn as_str(self) -> &'static str {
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

    pub fn resolved_for_variant(self, sandbox_available: bool) -> Self {
        match self {
            Self::MoreAuto if !sandbox_available => Self::Auto,
            other => other,
        }
    }
}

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

pub(crate) fn config_keys() -> Vec<KeyEntry> {
    vec![KeyEntry::of::<ApprovalModeKey>().when_unreadable(ApprovalMode::Manual.as_str())]
}
