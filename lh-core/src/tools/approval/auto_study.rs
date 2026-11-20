use rust_i18n::t;

use crate::configuration::{Configuration, ConfigurationKey, KeyEntry};

use super::strings::INVALID_AUTO_STUDY;

/// Whether entering `auto` in an unstudied project offers the study pass.
/// `never` is the user's persisted "never in this project" answer; the
/// `/learn-auto` command still starts the pass on demand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutoStudy {
    #[default]
    Ask,
    Never,
}

impl AutoStudy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Never => "never",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "ask" => Some(Self::Ask),
            "never" => Some(Self::Never),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoStudyKey;

impl ConfigurationKey for AutoStudyKey {
    const NAME: &'static str = "approval.auto_study";
    type Value = AutoStudy;
    fn parse(text: &str) -> Option<AutoStudy> {
        AutoStudy::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        Some("ask")
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_AUTO_STUDY, value = value).to_string()
    }
}

impl AutoStudyKey {
    pub fn resolve(configuration: &Configuration) -> AutoStudy {
        configuration
            .resolved_text(Self::NAME)
            .and_then(AutoStudy::parse)
            .unwrap_or_default()
    }
}

pub fn config_keys() -> Vec<KeyEntry> {
    vec![KeyEntry::of::<AutoStudyKey>()]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn the_study_choice_round_trips_and_defaults_to_ask() {
        for choice in [AutoStudy::Ask, AutoStudy::Never] {
            assert_eq!(AutoStudy::parse(choice.as_str()), Some(choice));
        }
        assert_eq!(AutoStudy::parse("sometimes"), None);
        assert_eq!(AutoStudyKey::default_text(), Some("ask"));
        assert_eq!(
            AutoStudyKey::invalid_message("sometimes"),
            "invalid auto study choice sometimes: expected ask or never"
        );
    }
}