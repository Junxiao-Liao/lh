use crate::provider::{
    DecisionModel, DecisionRequest, DecisionResponse, ProviderDeclaration, ProviderError,
    auth_headers::auth_headers,
    credentials::{CredentialStore, resolve_credential},
    decision,
    http::{HttpClient, LookupRequest, look_up},
};
use rust_i18n::t;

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
        let stored = if self.declaration.auth.is_none() {
            None
        } else {
            self.credentials
                .get(provider, self.declaration.auth.method_name())
                .await
                .map_err(|error| ProviderError::authentication(provider, error.to_string()))?
        };
        let env = self
            .declaration
            .auth
            .env_var_name(provider)
            .and_then(|name| std::env::var(name).ok());
        let credential =
            resolve_credential(&self.declaration.auth, stored, env).ok_or_else(|| {
                ProviderError::authentication(
                    provider,
                    t!(crate::provider::strings::NO_CREDENTIAL_CONFIGURED).as_ref(),
                )
            })?;

        let mut http_request = decision::build_request(&self.declaration.base_url, request);
        for (name, value) in auth_headers(&self.declaration, &credential) {
            http_request = http_request.with_header(&name, &value);
        }
        let response = look_up(&LookupRequest {
            http: &self.http,
            provider,
            model: Some(&request.model),
            request: &http_request,
        })
        .await?;
        decision::parse_response(provider, &response.body)
    }
}
