use std::sync::Arc;

use super::{
    CatalogFetcher, CredentialStore, DeclaredProvider, LoginRegistry, ModelReference, Provider,
    ProviderError, ProviderSet, http::HttpClient,
};

#[derive(Clone)]
pub struct ProviderFactory {
    providers: ProviderSet,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    login_flows: LoginRegistry,
    http: HttpClient,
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
        login_flows: LoginRegistry,
        http: HttpClient,
    ) -> Self {
        Self {
            providers,
            credentials,
            catalog,
            login_flows,
            http,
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
            self.http.clone(),
            self.login_flows.clone(),
        )?;
        Ok(ResolvedProvider {
            provider: Arc::new(provider),
            model,
        })
    }
}
