use rust_i18n::t;
use std::{borrow::Borrow, sync::Arc};

use sha2::{Digest, Sha256};
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use crate::{
    configuration::SharedConfiguration,
    provider::{
        AuthEntry, ModelCapabilities, ModelMessage, ModelProtocolStore, ModelRequest,
        ModelResponse, ModelStreamEvent, ProtocolKey, Provider, ProviderDeclaration, ProviderError,
        ProviderErrorKind, WireProtocol,
        catalog::CatalogFetcher,
        credentials::{Credential, CredentialStore, resolve_credential},
        formats::{self, WireFormat},
        http::{self, HttpClient, RetryPolicy},
        login::{LoginFlow, LoginRegistry},
        resolve_effective_format_name,
    },
    store::TimestampMs,
};

pub struct DeclaredProvider {
    declaration: ProviderDeclaration,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    http: HttpClient,
    login_flow: Option<Arc<dyn LoginFlow>>,
    configuration: Option<SharedConfiguration>,
    protocols: Option<ModelProtocolStore>,
}

impl DeclaredProvider {
    pub fn new(
        declaration: ProviderDeclaration,
        credentials: CredentialStore,
        catalog: CatalogFetcher,
        http: HttpClient,
        login_flows: impl Borrow<LoginRegistry>,
    ) -> Result<Self, ProviderError> {
        if formats::resolve(&declaration.format).is_none() {
            return Err(ProviderError::resolution(
                t!(
                    crate::provider::strings::UNKNOWN_FORMAT,
                    provider = declaration.id.as_str(),
                    format = declaration.format.as_str()
                )
                .to_string(),
            ));
        }
        let login_flow = match &declaration.auth {
            AuthEntry::Login { flow } => {
                let resolved = login_flows.borrow().resolve(flow).ok_or_else(|| {
                    ProviderError::resolution(
                        t!(
                            crate::provider::strings::UNKNOWN_LOGIN_FLOW,
                            provider = declaration.id.as_str(),
                            flow = flow.as_str()
                        )
                        .to_string(),
                    )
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
            configuration: None,
            protocols: None,
        })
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
                t!(crate::provider::strings::NO_CREDENTIAL).as_ref(),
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
                        t!(crate::provider::strings::NO_LOGIN_FLOW).as_ref(),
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
                    || self
                        .declaration
                        .models
                        .iter()
                        .any(|entry| entry.id == raw_model);
                let stripped_matches = entries.iter().any(|entry| entry.id == stripped)
                    || self
                        .declaration
                        .models
                        .iter()
                        .any(|entry| entry.id == stripped);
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
        let capabilities = entry.map_or_default(|entry| entry.capabilities());
        let format = entry.and_then(|entry| entry.format.clone());
        Ok((wire_model, capabilities, format))
    }

    async fn resolve_protocol_overrides(
        &self,
        raw_model: &str,
        wire_model: &str,
    ) -> (Option<WireProtocol>, WireProtocol) {
        let global = self
            .configuration
            .as_ref()
            .map_or(WireProtocol::Auto, |config| {
                ProtocolKey::resolve(&config.get())
            });
        let Some(store) = &self.protocols else {
            return (None, global);
        };
        let qualified = format!("{}/{wire_model}", self.declaration.id);
        let candidates = [raw_model, qualified.as_str(), wire_model];
        for candidate in candidates {
            if let Ok(Some((protocol, _))) = store.resolve(candidate).await {
                return (Some(protocol), global);
            }
        }
        (None, global)
    }

    async fn run(
        &self,
        request: &ModelRequest,
        credential: &Credential,
        now: TimestampMs,
        cancel: CancellationToken,
        stream: Option<UnboundedSender<ModelStreamEvent>>,
    ) -> Result<ModelResponse, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled(&self.declaration.id));
        }
        let catalog_headers = auth_headers(&self.declaration, credential);
        let (wire_model, capabilities, format_override) = self
            .resolve_wire_model_and_capabilities(&request.model, &catalog_headers, now)
            .await?;
        let (model_protocol, global_protocol) = self
            .resolve_protocol_overrides(&request.model, &wire_model)
            .await;
        let format_name = resolve_effective_format_name(
            &self.declaration,
            &wire_model,
            format_override.as_deref(),
            model_protocol,
            global_protocol,
        );
        let format = self.resolve_format(format_name)?;
        let headers = auth_headers_for_format(&self.declaration, credential, format_name);
        let endpoint = self.declaration.base_url.trim_end_matches('/');
        let endpoint_hash = Sha256::digest(endpoint.as_bytes());
        let source_model = format!("{endpoint_hash:x}:{}/{}", self.declaration.id, wire_model);
        let mut wire_request = request.clone();
        wire_request.model = wire_model;
        let thinking_level = formats::selected_level(format_name, &wire_request, &capabilities)
            .ok()
            .flatten();
        filter_reasoning_messages(&mut wire_request, format.name(), &source_model);
        let mut http_request = match &stream {
            Some(_) => format.build_stream_request(
                &self.declaration.base_url,
                &wire_request,
                &capabilities,
            ),
            None => format.build_request(&self.declaration.base_url, &wire_request, &capabilities),
        }
        .map_err(|error| error.with_request_metadata(format_name, thinking_level.clone()))?;
        for (name, value) in &headers {
            http_request = http_request.with_header(name, value);
        }
        let mut response = match stream {
            Some(events) => {
                let spec = http::ExecuteRequest {
                    http: &self.http,
                    format: &*format,
                    provider: &self.declaration.id,
                    request: &http_request,
                    policy: RetryPolicy::default(),
                };
                http::execute_stream(
                    &spec,
                    &|event| {
                        let _ = events.send(event);
                    },
                    &cancel,
                )
                .await
            }
            None => {
                http::execute_with_cancel(
                    &self.http,
                    &*format,
                    &self.declaration.id,
                    &http_request,
                    RetryPolicy::default(),
                    &cancel,
                )
                .await
            }
        }
        .map_err(|error| error.with_request_metadata(format_name, thinking_level.clone()))?;
        for block in &mut response.reasoning {
            block.source_model = Some(source_model.clone());
        }
        response.protocol = Some(format_name.to_owned());
        response.thinking_level = thinking_level;
        Ok(response)
    }

    fn resolve_format(&self, format_name: &str) -> Result<Box<dyn WireFormat>, ProviderError> {
        formats::resolve(format_name).ok_or_else(|| {
            ProviderError::resolution(
                t!(
                    crate::provider::strings::UNKNOWN_FORMAT,
                    provider = self.declaration.id.as_str(),
                    format = format_name
                )
                .to_string(),
            )
        })
    }

    async fn complete_with(
        &self,
        request: &ModelRequest,
        cancel: CancellationToken,
        stream: Option<UnboundedSender<ModelStreamEvent>>,
    ) -> Result<ModelResponse, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled(&self.declaration.id));
        }
        let now = wall_clock_ms();
        let credential = self.resolve_credential().await?;
        let credential = self.ensure_fresh(credential, now).await?;
        match self
            .run(request, &credential, now, cancel.clone(), stream.clone())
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

#[async_trait::async_trait]
impl Provider for DeclaredProvider {
    async fn complete(&self, request: &ModelRequest) -> Result<ModelResponse, ProviderError> {
        self.complete_with(request, CancellationToken::new(), None)
            .await
    }

    async fn complete_cancellable(
        &self,
        request: &ModelRequest,
        cancel: CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        self.complete_with(request, cancel, None).await
    }

    async fn complete_stream(
        &self,
        request: &ModelRequest,
        events: UnboundedSender<ModelStreamEvent>,
        cancel: CancellationToken,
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

pub(super) fn auth_headers_for_format(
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
                (Some(header), Some(prefix)) => {
                    (header.to_owned(), format!("{prefix}{}", api_key.expose()))
                }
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

fn filter_reasoning_messages(request: &mut ModelRequest, format_name: &str, source_model: &str) {
    request.messages.retain_mut(|message| {
        let ModelMessage::AssistantReasoning { blocks } = message else {
            return true;
        };
        blocks.retain(|block| {
            block.format == format_name
                && block
                    .source_model
                    .as_deref()
                    .is_none_or(|source| source == source_model)
        });
        !blocks.is_empty()
    });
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
            .map_or(0, |duration| duration.as_millis() as i64),
    )
}
