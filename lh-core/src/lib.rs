//! Core mechanism for `lh`.

rust_i18n::i18n!("locales");

pub mod project_state;
pub mod provider;
pub mod session_runner;
pub mod session_store;
pub mod tools;

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::{
        project_state::StateError,
        provider::ProviderError,
        session_runner::RunnerError,
        session_store::{EntryOrdinal, StoreError},
    };

    #[test]
    fn catalog_messages_render_the_previous_text() {
        assert_eq!(
            StateError::NotADirectory {
                path: PathBuf::from("/work")
            }
            .to_string(),
            "expected a directory at /work"
        );
        assert_eq!(
            StoreError::InvalidPayload.to_string(),
            "record payload must be valid JSON"
        );
        assert_eq!(
            StoreError::UnknownEntry {
                ordinal: EntryOrdinal(3)
            }
            .to_string(),
            "transcript entry 3 does not exist"
        );
        assert_eq!(
            RunnerError::EmptyInput.to_string(),
            "submitted input must not be empty"
        );
        assert_eq!(
            RunnerError::InvalidTranscript {
                ordinal: EntryOrdinal(7)
            }
            .to_string(),
            "transcript entry 7 is missing or carries a payload invalid for its kind"
        );
        assert_eq!(
            RunnerError::Interrupted.to_string(),
            "turn interrupted by the user; the session can resume"
        );
        assert_eq!(
            StoreError::InvalidTitle.to_string(),
            "invalid session title: titles must not be empty"
        );
        assert_eq!(
            StoreError::InvalidId("bad id".into()).to_string(),
            "invalid record id \"bad id\": expected 1\u{2013}128 ASCII letters, digits, hyphens or underscores"
        );
        assert_eq!(
            StoreError::SessionMismatch {
                path: PathBuf::from("/work/a.db"),
                expected: "a".into(),
                found: "b".into(),
            }
            .to_string(),
            "open /work/a.db: expected session \"a\", found \"b\""
        );
        assert_eq!(
            ProviderError::new("boom").to_string(),
            "provider failed: boom"
        );
    }

    #[test]
    fn every_catalog_key_resolves() {
        use rust_i18n::t;

        for line in include_str!("../locales/en.toml").lines() {
            let Some(rest) = line.strip_prefix('"') else {
                continue;
            };
            let Some(key) = rest.split('"').next() else {
                continue;
            };
            assert_ne!(&*t!(key), key, "catalog key {key} does not resolve");
        }
    }
}
