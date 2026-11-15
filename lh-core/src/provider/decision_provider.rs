//! A declared decision provider: serves fixed-option choices through the
//! decisions wire shape. It resolves an API-key credential and performs the
//! request itself; the declaration grants no network or credential access.

use crate::provider::{
    DecisionModel, DecisionRequest, DecisionResponse, ProviderDeclaration, ProviderError,
    credentials::{CredentialStore, api_key_env_var, resolve_credential},
    decision,
    declared_provider::auth_headers,
    http::HttpClient,
};

pub struct DecisionProvider {
    declaration: ProviderDeclaration,
    credentials: CredentialStore,
    http: HttpClient,
}

impl DecisionProvider {
    pub fn new(
        declaration: ProviderDeclaration,
        credentials: CredentialStore,
        http: HttpClient,
    ) -> Self {
        Self {
            declaration,
            credentials,
            http,
        }
    }
}

#[async_trait::async_trait]
impl DecisionModel for DecisionProvider {
    async fn decide(&self, request: &DecisionRequest) -> Result<DecisionResponse, ProviderError> {
        let provider = &self.declaration.id;
        let stored = self
            .credentials
            .get(provider, self.declaration.auth.method_name())
            .await
            .map_err(|error| ProviderError::authentication(provider, error.to_string()))?;
        let env = std::env::var(api_key_env_var(provider)).ok();
        let credential =
            resolve_credential(&self.declaration.auth, stored, env).ok_or_else(|| {
                ProviderError::authentication(provider, "no credential is configured")
            })?;

        let mut http_request = decision::build_request(&self.declaration.base_url, request);
        for (name, value) in auth_headers(&self.declaration.format, &credential) {
            http_request = http_request.with_header(&name, &value);
        }
        let http = self.http.clone();
        let provider = provider.clone();
        let response = tokio::task::spawn_blocking(move || http.send(&http_request))
            .await
            .map_err(|error| ProviderError::network(&provider, error.to_string()))?
            .map_err(|error| ProviderError::network(&provider, error.to_string()))?;
        if response.status >= 400 {
            return Err(decision::classify_error(
                &provider,
                response.status,
                &response.body,
            ));
        }
        decision::parse_response(&provider, &response.body)
    }
}
