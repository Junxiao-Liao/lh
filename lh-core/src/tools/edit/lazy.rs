use rust_i18n::t;

use crate::{
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::ModelReference,
};

use super::strings::EDIT_APPLY_MODEL_INVALID;

/// The `edit.apply_model` configuration key: the fast-apply model for lazy
/// edits, a provider/model reference defaulting to the session model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplyModelKey;

impl ConfigurationKey for ApplyModelKey {
    const NAME: &'static str = "edit.apply_model";
    type Value = ModelReference;
    fn parse(text: &str) -> Option<ModelReference> {
        ModelReference::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(EDIT_APPLY_MODEL_INVALID, value = value).to_string()
    }
}

impl ApplyModelKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

pub fn config_keys() -> Vec<KeyEntry> {
    vec![KeyEntry::of::<ApplyModelKey>()]
}

/// The apply model's answer is the whole merged file; a single code fence
/// around it is stripped, anything else is taken verbatim.
pub fn merged_content(response: &str) -> Option<String> {
    let trimmed = response.trim();
    if trimmed.is_empty() {
        return None;
    }
    let unfenced = if trimmed.starts_with("```") && trimmed.ends_with("```") {
        match response.split_once('\n') {
            Some((_, rest)) => rest.strip_suffix("```").unwrap_or(rest),
            None => "",
        }
    } else {
        response
    };
    (!unfenced.trim().is_empty()).then(|| unfenced.to_owned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_fenced_answer_is_unwrapped_and_an_empty_one_refused() {
        assert_eq!(
            merged_content("```rust\nfn main() {}\n```").as_deref(),
            Some("fn main() {}\n")
        );
        assert_eq!(
            merged_content("plain\ntext").as_deref(),
            Some("plain\ntext")
        );
        assert_eq!(merged_content("   "), None);
        assert_eq!(merged_content("```\n```"), None);
    }

    #[test]
    fn the_key_parses_provider_model_references() {
        assert!(ApplyModelKey::parse("openrouter/anthropic/claude").is_some());
        assert!(ApplyModelKey::parse("no-slash").is_none());
        assert_eq!(ApplyModelKey::default_text(), None);
    }
}
