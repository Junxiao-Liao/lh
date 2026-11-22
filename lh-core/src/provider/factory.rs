//! Provider resolution for auxiliary models: a child session may run a
//! different provider/model than its parent, so the engine builds a turn
//! provider for any declared reference instead of inheriting the parent's.

use std::sync::Arc;

use super::{
    CatalogFetcher, CredentialStore, DeclaredProvider, ModelReference, OpenAiLogin, Provider,
    ProviderError, ProviderSet, http::HttpClient,
};

#[derive(Clone)]
pub struct ProviderFactory {
    providers: ProviderSet,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    login: OpenAiLogin,
}

pub struct ResolvedProvider {
    pub provider: Arc<dyn Provider>,
    pub model: String,
}

impl ProviderFactory {
    pub fn new(
        providers: ProviderSet,
        credentials: CredentialStore,
        catalog: CatalogFetcher,
        login: OpenAiLogin,
    ) -> Self {
        Self {
            providers,
            credentials,
            catalog,
            login,
        }
    }

    pub fn providers(&self) -> &ProviderSet {
        &self.providers
    }

    pub fn resolve(&self, reference: &ModelReference) -> Result<ResolvedProvider, ProviderError> {
        let (declaration, model) = self.providers.resolve_model(reference)?;
        let provider = DeclaredProvider::new(
            declaration.clone(),
            self.credentials.clone(),
            self.catalog.clone(),
            HttpClient::new(),
            self.login.clone(),
        )?;
        Ok(ResolvedProvider {
            provider: Arc::new(provider),
            model,
        })
    }
}