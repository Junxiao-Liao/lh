use rust_i18n::t;

use crate::configuration::{Configuration, ConfigurationKey, KeyEntry};

use super::strings::UNKNOWN_EDIT_MODE;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditMode {
    #[default]
    Exact,
    Hashline,
    SearchReplace,
    Patch,
    Lazy,
}

impl EditMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::Hashline => "hashline",
            Self::SearchReplace => "search_replace",
            Self::Patch => "patch",
            Self::Lazy => "lazy",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "exact" => Some(Self::Exact),
            "hashline" => Some(Self::Hashline),
            "search_replace" => Some(Self::SearchReplace),
            "patch" => Some(Self::Patch),
            "lazy" => Some(Self::Lazy),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditModeKey;

impl ConfigurationKey for EditModeKey {
    const NAME: &'static str = "edit.mode";
    type Value = EditMode;
    fn parse(text: &str) -> Option<EditMode> {
        EditMode::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("exact")
    }
    fn invalid_message(value: &str) -> String {
        t!(UNKNOWN_EDIT_MODE, value = value).to_string()
    }
}

impl EditModeKey {
    pub fn resolve(configuration: &Configuration) -> EditMode {
        configuration
            .resolved_text(Self::NAME)
            .and_then(EditMode::parse)
            .unwrap_or_default()
    }
}

pub(super) fn config_keys() -> Vec<KeyEntry> {
    vec![KeyEntry::of::<EditModeKey>()]
}
