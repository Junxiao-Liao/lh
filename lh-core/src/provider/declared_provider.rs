use rust_i18n::t;
use std::{
    borrow::Borrow,
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};

use sha2::{Digest, Sha256};
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

use crate::{
    configuration::SharedConfiguration,
    provider::{
        AuthEntry, ModelCapabilities, ModelEntry, ModelMessage, ModelProtocolStore, ModelRequest,
        ModelResponse, ModelStreamEvent, ProtocolKey, Provider, ProviderDeclaration, ProviderError,
        ProviderErrorKind, RetryPatience, WireProtocol,
        catalog::CatalogFetcher,
        credentials::{Credential, CredentialStore, LoginTokens, resolve_credential},
        formats::{self, WireFormat, lower_output_limit},
        http::{self, HttpClient, Retries},
        login::{LoginFlow, LoginRegistry},
        resolve_effective_format_name,
        strings::MODEL_LIST_MISSING,
    },
    store::TimestampMs,
};

struct RequestControl<'a> {
    patience: RetryPatience,
    events: &'a UnboundedSender<ModelStreamEvent>,
    cancel: &'a CancellationToken,
}

struct WireCall<'a> {
    format: &'a dyn WireFormat,
    request: &'a ModelRequest,
    headers: &'a [(String, String)],
}

pub struct DeclaredProvider {
    declaration: ProviderDeclaration,
    credentials: CredentialStore,
    catalog: CatalogFetcher,
    http: HttpClient,
    login_flow: Option<Arc<dyn LoginFlow>>,
    configuration: Option<SharedConfiguration>,
    protocols: Option<ModelProtocolStore>,
    output_limits: Mutex<HashMap<String, u64>>,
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
            output_limits: Mutex::default(),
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
        control: &RequestControl<'_>,
    ) -> Result<Credential, ProviderError> {
        let now = wall_clock_ms();
        match credential {
            Credential::Login(tokens) if tokens.expires_at_ms.0 <= now.0 + 60_000 => {
                let still_valid = tokens.expires_at_ms.0 > now.0;
                match self
                    .login_flow()?
                    .refresh(&self.declaration.id, &tokens, now)
                    .await
                {
                    Ok(refreshed) => Ok(Credential::Login(refreshed)),
                    Err(error) if error.is_retryable() && still_valid => {
                        Ok(Credential::Login(tokens))
                    }
                    Err(error) => self.refresh_after(error, &tokens, control).await,
                }
            }
            other => Ok(other),
        }
    }

    fn login_flow(&self) -> Result<&Arc<dyn LoginFlow>, ProviderError> {
        self.login_flow.as_ref().ok_or_else(|| {
            ProviderError::refresh_failed(
                &self.declaration.id,
                t!(crate::provider::strings::NO_LOGIN_FLOW).as_ref(),
            )
        })
    }

    async fn refresh_after(
        &self,
        first_failure: ProviderError,
        tokens: &LoginTokens,
        control: &RequestControl<'_>,
    ) -> Result<Credential, ProviderError> {
        let flow = self.login_flow()?;
        let on_pause = |pause| {
            let _ = control.events.send(ModelStreamEvent::RequestPaused(pause));
        };
        let mut retries = Retries::new(control.patience);
        let mut failure = first_failure;
        loop {
            retries
                .pause_after(failure.into(), false, &on_pause, control.cancel)
                .await?;
            match flow
                .refresh(&self.declaration.id, tokens, wall_clock_ms())
                .await
            {
                Ok(refreshed) => return Ok(Credential::Login(refreshed)),
                Err(error) => failure = error,
            }
        }
    }

    async fn resolve_wire_model_and_capabilities(
        &self,
        raw_model: &str,
        headers: Vec<(String, String)>,
        now: TimestampMs,
        control: &RequestControl<'_>,
    ) -> Result<(String, ModelCapabilities, Option<String>), ProviderError> {
        let provider = self.declaration.id.as_str();
        let on_failure = |error: &ProviderError| {
            let _ = control.events.send(ModelStreamEvent::Notice(
                t!(
                    MODEL_LIST_MISSING,
                    provider = provider,
                    detail = error.message.as_str()
                )
                .to_string(),
            ));
        };
        let fetched = tokio::select! {
            biased;
            _ = control.cancel.cancelled() => return Err(ProviderError::cancelled(provider)),
            models = self
                .catalog
                .known_models(&self.declaration, headers, now, on_failure) => models,
        };
        let find = |model_id| self.declaration.find_model_among(&fetched, model_id);
        let prefix = format!("{}/", self.declaration.id);
        let (wire_model, entry) = match raw_model.strip_prefix(&prefix) {
            Some(stripped) if !stripped.is_empty() => match (find(stripped), find(raw_model)) {
                (None, Some(entry)) => (raw_model, Some(entry)),
                (entry, _) => (stripped, entry),
            },
            _ => (raw_model, find(raw_model)),
        };
        let capabilities = entry.as_ref().map_or_default(ModelEntry::capabilities);
        let format = entry.and_then(|entry| entry.format);
        Ok((wire_model.to_owned(), capabilities, format))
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
        control: &RequestControl<'_>,
    ) -> Result<ModelResponse, ProviderError> {
        let catalog_headers = auth_headers(&self.declaration, credential);
        let (wire_model, mut capabilities, format_override) = self
            .resolve_wire_model_and_capabilities(&request.model, catalog_headers, now, control)
            .await?;
        if let Some(limit) = self.accepted_output_limit(&wire_model) {
            capabilities.output_limit = Some(limit);
        }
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
        let endpoint = self.declaration.base_url.trim_end_matches('/');
        let endpoint_hash = Sha256::digest(endpoint.as_bytes());
        let source_model = format!("{endpoint_hash:x}:{}/{}", self.declaration.id, wire_model);
        let mut wire_request = request.clone();
        wire_request.model = wire_model;
        let thinking_level = formats::selected_level(format_name, &wire_request, &capabilities)
            .ok()
            .flatten();
        filter_reasoning_messages(&mut wire_request, format.name(), &source_model);
        let call = WireCall {
            format: &*format,
            request: &wire_request,
            headers: &auth_headers_for_format(&self.declaration, credential, format_name),
        };
        let mut response = self
            .send_within_output_limit(&call, capabilities, control)
            .await
            .map_err(|error| error.with_request_metadata(format_name, thinking_level.clone()))?;
        for block in &mut response.reasoning {
            block.source_model = Some(source_model.clone());
        }
        response.protocol = Some(format_name.to_owned());
        response.thinking_level = thinking_level;
        Ok(response)
    }

    async fn send_within_output_limit(
        &self,
        call: &WireCall<'_>,
        mut capabilities: ModelCapabilities,
        control: &RequestControl<'_>,
    ) -> Result<ModelResponse, ProviderError> {
        loop {
            let error = match self.send(call, &capabilities, control).await {
                Ok(response) => return Ok(response),
                Err(error) => error,
            };
            let lower_limit = call
                .format
                .output_tokens_asked_for(call.request, &capabilities)
                .and_then(|asked| lower_output_limit(&error, asked));
            let Some(limit) = lower_limit else {
                return Err(error);
            };
            if error.kind == ProviderErrorKind::InvalidRequest {
                self.output_limits
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(call.request.model.clone(), limit);
            }
            capabilities.output_limit = Some(limit);
        }
    }

    fn accepted_output_limit(&self, wire_model: &str) -> Option<u64> {
        self.output_limits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(wire_model)
            .copied()
    }

    async fn send(
        &self,
        call: &WireCall<'_>,
        capabilities: &ModelCapabilities,
        control: &RequestControl<'_>,
    ) -> Result<ModelResponse, ProviderError> {
        let mut request =
            call.format
                .build_request(&self.declaration.base_url, call.request, capabilities)?;
        for (name, value) in call.headers {
            request = request.with_header(name, value);
        }
        let spec = http::ExecuteRequest {
            http: &self.http,
            format: call.format,
            provider: &self.declaration.id,
            request: &request,
            patience: control.patience,
        };
        let on_event = |event| {
            let _ = control.events.send(event);
        };
        http::execute_stream(&spec, &on_event, control.cancel).await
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
}

#[async_trait::async_trait]
impl Provider for DeclaredProvider {
    async fn find_model(&self, model_id: &str) -> Option<ModelEntry> {
        self.declaration
            .find_model(self.catalog.store(), model_id)
            .await
    }

    async fn complete_stream(
        &self,
        request: &ModelRequest,
        events: UnboundedSender<ModelStreamEvent>,
        cancel: CancellationToken,
    ) -> Result<ModelResponse, ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::cancelled(&self.declaration.id));
        }
        let control = RequestControl {
            patience: request.patience,
            events: &events,
            cancel: &cancel,
        };
        let credential = self.resolve_credential().await?;
        let credential = self.ensure_fresh(credential, &control).await?;
        let now = wall_clock_ms();
        match self.run(request, &credential, now, &control).await {
            Err(error)
                if error.kind == ProviderErrorKind::Authentication && self.login_flow.is_some() =>
            {
                let Credential::Login(tokens) = &credential else {
                    return Err(error);
                };
                let refreshed = match self
                    .login_flow()?
                    .refresh(&self.declaration.id, tokens, now)
                    .await
                {
                    Ok(refreshed) => Credential::Login(refreshed),
                    Err(error) => self.refresh_after(error, tokens, &control).await?,
                };
                self.run(request, &refreshed, now, &control).await
            }
            result => result,
        }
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
