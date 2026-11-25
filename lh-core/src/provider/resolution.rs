//! Provider resolution: the bundled declaration plus user declarations merged
//! by id, format validation, and model-reference splitting. A malformed or
//! unknown-format declaration is reported by name and skipped without disabling
//! the others.

use std::collections::HashMap;

use super::{bundled, formats};
use crate::provider::{ModelReference, ProviderDeclaration, ProviderError};

pub const DECISIONS_FORMAT: &str = "decisions";

#[derive(Clone, Default)]
pub struct ProviderSet {
    declarations: HashMap<String, ProviderDeclaration>,
}

impl ProviderSet {
    pub fn new(user_declarations: Vec<ProviderDeclaration>) -> (Self, Vec<ProviderError>) {
        let mut declarations = HashMap::new();
        let bundled = bundled::openrouter();
        declarations.insert(bundled.id.clone(), bundled);
        let mut errors = Vec::new();
        for declaration in user_declarations {
            if formats::resolve(&declaration.format).is_none()
                && declaration.format != DECISIONS_FORMAT
            {
                errors.push(ProviderError::resolution(format!(
                    "provider {} names unknown format {}",
                    declaration.id, declaration.format
                )));
                continue;
            }
            declarations.insert(declaration.id.clone(), declaration);
        }
        (Self { declarations }, errors)
    }

    pub fn get(&self, id: &str) -> Option<&ProviderDeclaration> {
        self.declarations.get(id)
    }

    pub fn declarations(&self) -> impl Iterator<Item = &ProviderDeclaration> {
        self.declarations.values()
    }

    /// Splits a provider/model reference into its declaration and model id. The
    /// model id may contain further slashes.
    pub fn resolve_model(
        &self,
        reference: &ModelReference,
    ) -> Result<(&ProviderDeclaration, String), ProviderError> {
        let (provider_id, model_id) = reference
            .as_str()
            .split_once('/')
            .ok_or_else(|| ProviderError::resolution("expected provider/model"))?;
        let declaration = self
            .get(provider_id)
            .ok_or_else(|| ProviderError::resolution(format!("unknown provider {provider_id}")))?;
        Ok((declaration, model_id.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::provider::AuthEntry;

    fn declaration(id: &str, format: &str) -> ProviderDeclaration {
        ProviderDeclaration {
            id: id.to_owned(),
            base_url: "https://api.example/v1".to_owned(),
            format: format.to_owned(),
            catalog_url: Some("https://api.example/v1/models".to_owned()),
            catalog_reader: Some("openai-list".to_owned()),
            models: Vec::new(),
            auth: AuthEntry::api_key(),
            extra_headers: Vec::new(),
        }
    }

    #[test]
    fn a_user_declaration_replaces_the_bundled_by_id() {
        let (set, errors) = ProviderSet::new(vec![declaration("openrouter", "responses")]);
        assert!(errors.is_empty());
        assert_eq!(set.get("openrouter").unwrap().format, "responses");
    }

    #[test]
    fn an_unknown_format_fails_by_name_without_disabling_others() {
        let (set, errors) = ProviderSet::new(vec![
            declaration("bad", "telepathy"),
            declaration("good", "messages"),
        ]);
        assert_eq!(errors.len(), 1);
        assert!(set.get("bad").is_none());
        assert!(set.get("good").is_some());
        assert!(set.get("openrouter").is_some());
    }

    #[test]
    fn a_model_reference_splits_provider_and_model() {
        let (set, _) = ProviderSet::new(vec![]);
        let reference = ModelReference::parse("openrouter/anthropic/claude").unwrap();
        let (declaration, model) = set.resolve_model(&reference).unwrap();
        assert_eq!(declaration.id, "openrouter");
        assert_eq!(model, "anthropic/claude");
    }

    #[test]
    fn an_undeclared_provider_fails_resolution() {
        let (set, _) = ProviderSet::new(vec![]);
        let reference = ModelReference::parse("nope/model").unwrap();
        assert!(set.resolve_model(&reference).is_err());
    }
}
