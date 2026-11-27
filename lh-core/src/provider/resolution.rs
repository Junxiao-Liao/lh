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
