//! The workflow configuration key: the shared default model for workflow
//! children. A per-agent `subagents.models.<agent>` override still wins; the
//! parent session model is never an implicit fallback.

use rust_i18n::t;

use crate::{
    configuration::{Configuration, ConfigurationKey, KeyEntry},
    provider::ModelReference,
};

use super::strings::INVALID_MODEL;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkflowsDefaultModelKey;

impl ConfigurationKey for WorkflowsDefaultModelKey {
    const NAME: &'static str = "workflows.default_model";
    type Value = ModelReference;
    fn parse(text: &str) -> Option<ModelReference> {
        ModelReference::parse(text)
    }
    fn default_text() -> Option<&'static str> {
        None
    }
    fn invalid_message(value: &str) -> String {
        t!(INVALID_MODEL, value = value).to_string()
    }
}

impl WorkflowsDefaultModelKey {
    pub fn resolve(configuration: &Configuration) -> Option<ModelReference> {
        configuration
            .resolved_text(Self::NAME)
            .and_then(ModelReference::parse)
    }
}

pub fn config_keys() -> Vec<KeyEntry> {
    vec![KeyEntry::of::<WorkflowsDefaultModelKey>()]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn the_key_parses_a_model_reference() {
        assert_eq!(
            WorkflowsDefaultModelKey::parse("openrouter/m")
                .map(|reference| reference.as_str().to_owned()),
            Some("openrouter/m".to_owned())
        );
        assert!(WorkflowsDefaultModelKey::parse("claude").is_none());
        assert_eq!(config_keys()[0].name(), "workflows.default_model");
    }
}