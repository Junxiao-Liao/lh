use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use sha2::{Digest, Sha256};
use tokio::sync::mpsc::UnboundedSender;

use crate::{
    provider::{
        AuthEntry, ModelCapabilities, ModelMessage, ModelRequest, ModelResponse, ModelStreamEvent,
        Provider, ProviderDeclaration, ProviderError, ProviderErrorKind,
        catalog::CatalogFetcher,
        credentials::{Credential, CredentialStore, resolve_credential},
        effective_format_name,
        formats::{self, WireFormat},
        http::{self, HttpClient, RetryPolicy},
        login::{LoginFlow, LoginRegistry},
    },
    store::TimestampMs,
};

pub struct DeclaredProvider {
    declaration: ProviderDeclaration,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    http: HttpClient,
    login_flow: Option<Arc<dyn LoginFlow>>,
}

impl DeclaredProvider {
    pub fn new(
        declaration: ProviderDeclaration,
        credentials: CredentialStore,
        catalog: CatalogFetcher,
        http: HttpClient,
        login_flows: LoginRegistry,
    ) -> Result<Self, ProviderError> {
        if formats::resolve(&declaration.format).is_none() {
            return Err(ProviderError::resolution(format!(
                "provider {} names unknown format {}",
                declaration.id, declaration.format
            )));
        }
        let login_flow = match &declaration.auth {
            AuthEntry::Login { flow } => {
                let resolved = login_flows.resolve(flow).ok_or_else(|| {
                    ProviderError::resolution(format!(
                        "provider {} names unknown login flow {flow}",
                        declaration.id
                    ))
                })?;
                Some(resolved)
            }
            AuthEntry::None | AuthEntry::ApiKey { .. } => None,
        };
        Ok(Self {
            declaration,
            credentials,
            catalog,
            http,
            login_flow,
        })
    }

    async fn resolve_credential(&self) -> Result<Credential, ProviderError> {
        if self.declaration.auth.is_none() {
            return Ok(Credential::None);
        }
        let provider = &self.declaration.id;
        let stored = self
            .credentials
            .get(provider, self.declaration.auth.method_name())
            .await
            .map_err(|error| ProviderError::authentication(provider, error.to_string()))?;
        let env = self
            .declaration
            .auth
            .env_var_name(provider)
            .and_then(|name| std::env::var(name).ok());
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
                let flow = self.login_flow.as_ref().ok_or_else(|| {
                    ProviderError::refresh_failed(
                        &self.declaration.id,
                        "no login flow is registered for this provider",
                    )
                })?;
                let refreshed = flow.refresh(&self.declaration.id, &tokens, now).await?;
                Ok(Credential::Login(refreshed))
            }
            other => Ok(other),
        }
    }

    async fn resolve_wire_model_and_capabilities(
        &self,
        raw_model: &str,
        headers: &[(String, String)],
        now: TimestampMs,
    ) -> Result<(String, ModelCapabilities, Option<String>), ProviderError> {
        let entries = if self.declaration.catalog_url.is_some() {
            match self.catalog.cached(&self.declaration.id).await? {
                Some(entries) => entries,
                None => {
                    self.catalog
                        .fetch(&self.declaration, headers.to_vec(), now)
                        .await?
                }
            }
        } else {
            self.declaration.models.clone()
        };
        let prefix = format!("{}/", self.declaration.id);
        let wire_model = match raw_model.strip_prefix(&prefix) {
            Some(stripped) if !stripped.is_empty() => {
                let raw_matches = entries.iter().any(|entry| entry.id == raw_model)
                    || self.declaration.models.iter().any(|entry| entry.id == raw_model);
                let stripped_matches = entries.iter().any(|entry| entry.id == stripped)
                    || self.declaration.models.iter().any(|entry| entry.id == stripped);
                if raw_matches && !stripped_matches {
                    raw_model.to_owned()
                } else {
                    stripped.to_owned()
                }
            }
            _ => raw_model.to_owned(),
        };
        let entry = entries
            .iter()
            .find(|entry| entry.id == wire_model)
            .or_else(|| {
                self.declaration
                    .models
                    .iter()
                    .find(|entry| entry.id == wire_model)
            });
        let capabilities = entry
            .map(|entry| entry.capabilities())
            .unwrap_or_default();
        let format = entry.and_then(|entry| entry.format.clone());
        Ok((wire_model, capabilities, format))
    }

    async fn run(
        &self,
        request: &ModelRequest,
        credential: &Credential,
        now: TimestampMs,
        cancel: Arc<AtomicBool>,
        stream: Option<UnboundedSender<ModelStreamEvent>>,
    ) -> Result<ModelResponse, ProviderError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProviderError::cancelled(&self.declaration.id));
        }
        let catalog_headers = auth_headers(&self.declaration, credential);
        let (wire_model, capabilities, format_override) = self
            .resolve_wire_model_and_capabilities(&request.model, &catalog_headers, now)
            .await?;
        let format_name = effective_format_name(
            &self.declaration,
            &wire_model,
            format_override.as_deref(),
        );
        let resolved_format = formats::resolve(format_name).ok_or_else(|| {
            ProviderError::resolution(format!(
                "provider {} names unknown format {format_name}",
                self.declaration.id
            ))
        })?;
        let format: Arc<dyn WireFormat> = Arc::from(resolved_format);
        let headers = auth_headers_for_format(&self.declaration, credential, format_name);
        let endpoint = self.declaration.base_url.trim_end_matches('/');
        let endpoint_hash = Sha256::digest(endpoint.as_bytes());
        let source_model = format!("{endpoint_hash:x}:{}/{}", self.declaration.id, wire_model);
        let mut wire_request = request.clone();
        wire_request.model = wire_model;
        wire_request.messages.retain_mut(|message| {
            let ModelMessage::AssistantReasoning { blocks } = message else {
                return true;
            };
            blocks.retain(|block| {
                block.format == format.name()
                    && block.source_model.as_deref().is_none_or(|source| source == source_model)
            });
            !blocks.is_empty()
        });
        let mut http_request = match &stream {
            Some(_) => {
                format.build_stream_request(&self.declaration.base_url, &wire_request, &capabilities)?
            }
            None => {
                format.build_request(&self.declaration.base_url, &wire_request, &capabilities)?
            }
        };
        for (name, value) in &headers {
            http_request = http_request.with_header(name, value);
        }
        let http = self.http.clone();
        let format = Arc::clone(&format);
        let provider = self.declaration.id.clone();
        let cancel_blocking = Arc::clone(&cancel);
        let handle = tokio::task::spawn_blocking(move || match stream {
            Some(events) => http::execute_stream(
                &http,
                &*format,
                &provider,
                &http_request,
                RetryPolicy::default(),
                &|event| {
                    let _ = events.send(event);
                },
                &cancel_blocking,
            ),
            None => http::execute_with_cancel(
                &http,
                &*format,
                &provider,
                &http_request,
                RetryPolicy::default(),
                &cancel_blocking,
            ),
        });
        let provider_id = self.declaration.id.clone();
        tokio::select! {
            joined = handle => {
                let mut response = joined.map_err(|error| ProviderError::network(&provider_id, error.to_string()))??;
                for block in &mut response.reasoning {
                    block.source_model = Some(source_model.clone());
                }
                Ok(response)
            }
            _ = wait_for_cancel(cancel) => {
                Err(ProviderError::cancelled(&provider_id))
            }
        }
    }

    async fn complete_with(
        &self,
        request: &ModelRequest,
        cancel: Arc<AtomicBool>,
        stream: Option<UnboundedSender<ModelStreamEvent>>,
    ) -> Result<ModelResponse, ProviderError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(ProviderError::cancelled(&self.declaration.id));
        }
        let now = wall_clock_ms();
        let credential = self.resolve_credential().await?;
        let credential = self.ensure_fresh(credential, now).await?;
        match self
            .run(request, &credential, now, Arc::clone(&cancel), stream.clone())
            .await
        {
            Err(error)
                if error.kind == ProviderErrorKind::Authentication
                    && matches!(credential, Credential::Login(_)) =>
            {
                let Credential::Login(tokens) = &credential else {
                    return Err(error);
                };
                let flow = self.login_flow.as_ref().ok_or(error)?;
                let refreshed = flow.refresh(&self.declaration.id, tokens, now).await?;
                self.run(request, &Credential::Login(refreshed), now, cancel, stream)
                    .await
            }
            result => result,
        }
    }
}

async fn wait_for_cancel(cancel: Arc<AtomicBool>) {
    while !cancel.load(Ordering::Relaxed) {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

#[async_trait::async_trait]
impl Provider for DeclaredProvider {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.complete_with(request, Arc::new(AtomicBool::new(false)), None)
            .await
    }

    async fn complete_cancellable(
        &self,
        request: &ModelRequest,
        cancel: Arc<AtomicBool>,
    ) -> Result<ModelResponse, ProviderError> {
        self.complete_with(request, cancel, None).await
    }

    async fn complete_stream(
        &self,
        request: &ModelRequest,
        events: UnboundedSender<ModelStreamEvent>,
        cancel: Arc<AtomicBool>,
    ) -> Result<ModelResponse, ProviderError> {
        self.complete_with(request, cancel, Some(events)).await
    }
}

pub fn auth_headers(
    declaration: &ProviderDeclaration,
    credential: &Credential,
) -> Vec<(String, String)> {
    auth_headers_for_format(declaration, credential, &declaration.format)
}

pub fn auth_headers_for_format(
    declaration: &ProviderDeclaration,
    credential: &Credential,
    format_name: &str,
) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    match credential {
        Credential::None => {}
        Credential::ApiKey { api_key } => {
            let (custom_header, custom_prefix) = match &declaration.auth {
                AuthEntry::ApiKey { header, prefix, .. } => (header.as_deref(), prefix.as_deref()),
                _ => (None, None),
            };
            let (name, value) = match (custom_header, custom_prefix) {
                (Some(header), Some(prefix)) => (
                    header.to_owned(),
                    format!("{prefix}{}", api_key.expose()),
                ),
                (Some(header), None) => (header.to_owned(), api_key.expose().to_owned()),
                (None, Some(prefix)) => {
                    let default_header = default_auth_header(format_name);
                    (
                        default_header.to_owned(),
                        format!("{prefix}{}", api_key.expose()),
                    )
                }
                (None, None) => match format_name {
                    "messages" => ("x-api-key".to_owned(), api_key.expose().to_owned()),
                    "gemini" => ("x-goog-api-key".to_owned(), api_key.expose().to_owned()),
                    _ => (
                        "authorization".to_owned(),
                        format!("Bearer {}", api_key.expose()),
                    ),
                },
            };
            headers.push((name, value));
        }
        Credential::Login(tokens) => {
            headers.push((
                "authorization".to_owned(),
                format!("Bearer {}", tokens.access_token.expose()),
            ));
        }
    }
    headers.extend(declaration.extra_headers.iter().cloned());
    headers
}

fn default_auth_header(format: &str) -> &'static str {
    match format {
        "messages" => "x-api-key",
        "gemini" => "x-goog-api-key",
        _ => "authorization",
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
