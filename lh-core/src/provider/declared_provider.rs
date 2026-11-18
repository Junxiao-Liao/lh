//! A declared provider serving turns: it resolves one credential and one model
//! capability set per request, translates through its wire format and executes
//! with retry. An authentication failure on a subscription credential refreshes
//! once and retries; a second failure reaches the caller.

use std::sync::{
    Arc,
    atomic::AtomicBool,
};

use tokio::sync::mpsc::UnboundedSender;

use crate::{
    provider::{
        ModelCapabilities, ModelRequest, ModelResponse, ModelStreamEvent, Provider,
        ProviderDeclaration, ProviderError, ProviderErrorKind,
        catalog::CatalogFetcher,
        credentials::{Credential, CredentialStore, api_key_env_var, resolve_credential},
        formats::{self, WireFormat},
        http::{self, HttpClient, RetryPolicy},
        login::OpenAiLogin,
    },
    store::TimestampMs,
};

pub struct DeclaredProvider {
    declaration: ProviderDeclaration,
    format: Arc<dyn WireFormat>,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    http: HttpClient,
    login: OpenAiLogin,
}

impl DeclaredProvider {
    pub fn new(
        declaration: ProviderDeclaration,
        credentials: CredentialStore,
        catalog: CatalogFetcher,
        http: HttpClient,
        login: OpenAiLogin,
    ) -> Result<Self, ProviderError> {
        let format = formats::resolve(&declaration.format).ok_or_else(|| {
            ProviderError::resolution(format!(
                "provider {} names unknown format {}",
                declaration.id, declaration.format
            ))
        })?;
        Ok(Self {
            declaration,
            format: Arc::from(format),
            credentials,
            catalog,
            http,
            login,
        })
    }

    async fn resolve_credential(&self) -> Result<Credential, ProviderError> {
        let provider = &self.declaration.id;
        let stored = self
            .credentials
            .get(provider, self.declaration.auth.method_name())
            .await
            .map_err(|error| ProviderError::authentication(provider, error.to_string()))?;
        let env = std::env::var(api_key_env_var(provider)).ok();
        resolve_credential(&self.declaration.auth, stored, env).ok_or_else(|| {
            ProviderError::authentication(
                provider,
                "no credential is configured; set an API key or sign in",
            )
        })
    }

    async fn ensure_fresh(
        &self,
        credential: Credential,
        now: TimestampMs,
    ) -> Result<Credential, ProviderError> {
        match credential {
            Credential::Login(tokens) if tokens.expires_at_ms.0 <= now.0 + 60_000 => {
                let refreshed = self
                    .login
                    .refresh(&self.declaration.id, &tokens, now)
                    .await?;
                Ok(Credential::Login(refreshed))
            }
            other => Ok(other),
        }
    }

    async fn capabilities(
        &self,
        model_id: &str,
        headers: &[(String, String)],
        now: TimestampMs,
    ) -> Result<ModelCapabilities, ProviderError> {
        let entries = match self.catalog.cached(&self.declaration.id).await? {
            Some(entries) => entries,
            None => {
                self.catalog
                    .fetch(&self.declaration, headers.to_vec(), now)
                    .await?
            }
        };
        Ok(entries
            .iter()
            .find(|entry| entry.id == model_id)
            .map(|entry| entry.capabilities())
            .unwrap_or_default())
    }

    async fn run(
        &self,
        request: &ModelRequest,
        credential: &Credential,
        now: TimestampMs,
        stream: Option<StreamControl>,
    ) -> Result<ModelResponse, ProviderError> {
        let headers = auth_headers(&self.declaration.format, credential);
        let capabilities = self.capabilities(&request.model, &headers, now).await?;
        let mut http_request = match &stream {
            Some(_) => {
                self.format
                    .build_stream_request(&self.declaration.base_url, request, &capabilities)?
            }
            None => {
                self.format
                    .build_request(&self.declaration.base_url, request, &capabilities)?
            }
        };
        for (name, value) in &headers {
            http_request = http_request.with_header(name, value);
        }
        let http = self.http.clone();
        let format = Arc::clone(&self.format);
        let provider = self.declaration.id.clone();
        tokio::task::spawn_blocking(move || match stream {
            Some(control) => http::execute_stream(
                &http,
                &*format,
                &provider,
                &http_request,
                RetryPolicy::default(),
                &|event| {
                    let _ = control.events.send(event);
                },
                &control.cancel,
            ),
            None => http::execute(
                &http,
                &*format,
                &provider,
                &http_request,
                RetryPolicy::default(),
            ),
        })
        .await
        .map_err(|error| ProviderError::network(&self.declaration.id, error.to_string()))?
    }

    async fn complete_with(
        &self,
        request: &ModelRequest,
        stream: Option<StreamControl>,
    ) -> Result<ModelResponse, ProviderError> {
        let now = wall_clock_ms();
        let credential = self.resolve_credential().await?;
        let credential = self.ensure_fresh(credential, now).await?;
        match self.run(request, &credential, now, stream.clone()).await {
            Err(error)
                if error.kind == ProviderErrorKind::Authentication
                    && matches!(credential, Credential::Login(_)) =>
            {
                let Credential::Login(tokens) = &credential else {
                    return Err(error);
                };
                let refreshed = self
                    .login
                    .refresh(&self.declaration.id, tokens, now)
                    .await?;
                self.run(request, &Credential::Login(refreshed), now, stream)
                    .await
            }
            result => result,
        }
    }
}

#[derive(Clone)]
struct StreamControl {
    events: UnboundedSender<ModelStreamEvent>,
    cancel: Arc<AtomicBool>,
}

#[async_trait::async_trait]
impl Provider for DeclaredProvider {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.complete_with(request, None).await
    }

    async fn complete_stream(
        &self,
        request: &ModelRequest,
        events: UnboundedSender<ModelStreamEvent>,
        cancel: Arc<AtomicBool>,
    ) -> Result<ModelResponse, ProviderError> {
        self.complete_with(request, Some(StreamControl { events, cancel }))
            .await
    }
}

pub(crate) fn auth_headers(format: &str, credential: &Credential) -> Vec<(String, String)> {
    match credential {
        Credential::ApiKey { api_key } => {
            if format == "messages" {
                vec![("x-api-key".to_owned(), api_key.expose().to_owned())]
            } else {
                vec![(
                    "authorization".to_owned(),
                    format!("Bearer {}", api_key.expose()),
                )]
            }
        }
        Credential::Login(tokens) => vec![(
            "authorization".to_owned(),
            format!("Bearer {}", tokens.access_token.expose()),
        )],
    }
}

pub(crate) fn wall_clock_ms() -> TimestampMs {
    TimestampMs(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0),
    )
}
