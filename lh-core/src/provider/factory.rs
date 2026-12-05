use std::sync::Arc;

use crate::configuration::SharedConfiguration;

use super::{
    CatalogFetcher, CredentialStore, DeclaredProvider, LoginRegistry, ModelProtocolStore,
    ModelReference, Provider, ProviderError, ProviderSet, http::HttpClient,
};

#[derive(Clone)]
pub struct ProviderFactory {
    providers: ProviderSet,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    login_flows: LoginRegistry,
    http: HttpClient,
    configuration: Option<SharedConfiguration>,
    protocols: Option<ModelProtocolStore>,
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
            configuration: None,
            protocols: None,
        }
    }

    pub fn with_protocol_sources(
        mut self,
        configuration: SharedConfiguration,
        protocols: ModelProtocolStore,
    ) -> Self {
        self.configuration = Some(configuration);
        self.protocols = Some(protocols);
        self
    }

    pub fn providers(&self) -> &ProviderSet {
        &self.providers
    }

    pub fn resolve(&self, reference: &ModelReference) -> Result<ResolvedProvider, ProviderError> {
        let (declaration, model) = self.providers.resolve_model(reference)?;
        let mut provider = DeclaredProvider::new(
            declaration.clone(),
            self.credentials.clone(),
            self.catalog.clone(),
            self.http.clone(),
            self.login_flows.clone(),
        )?;
        if let (Some(configuration), Some(protocols)) = (&self.configuration, &self.protocols) {
            provider = provider.with_protocol_sources(configuration.clone(), protocols.clone());
        }
        Ok(ResolvedProvider {
            provider: Arc::new(provider),
            model,
        })
    }
}
