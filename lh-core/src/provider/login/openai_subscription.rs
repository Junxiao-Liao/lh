//! The OpenAI subscription login: the official Sign in with ChatGPT open-source
//! flow. Dynamic client registration on first sign-in, a loopback callback with
//! state and PKCE, JWKS-validated ID token, rotating refresh and revocation.
//! Core owns the flow because it writes the credential store; extensions stay
//! credential-blind.

use std::time::Duration;

use serde_json::Value;

use super::{
    callback::{Callback, CallbackServer},
    host_identity::ensure_host_id,
    id_token::{self, IdClaims},
    jwks,
    oauth::{self, AGENT_NAME, AuthorizeRequest, DYNAMIC_CLIENT, Endpoints, PLAN_SCOPE},
    pkce::{self, Pkce},
};
use crate::{
    provider::{
        ProviderError,
        credentials::{Credential, CredentialStore, LoginTokens, Secret},
        http::{HttpClient, HttpRequest},
    },
    store::TimestampMs,
};

pub const FLOW_NAME: &str = "openai-subscription";
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Clone)]
pub struct OpenAiLogin {
    endpoints: Endpoints,
    http: HttpClient,
    store: CredentialStore,
}

/// A pending authorization: the URL the frontend opens and the state needed to
/// complete the exchange. The callback listener is already bound.
pub struct LoginAttempt {
    pub authorize_url: String,
    server: CallbackServer,
    state: String,
    nonce: String,
    pkce: Pkce,
    client_id: String,
    redirect_uri: String,
    is_new_registration: bool,
}

struct WellKnown {
    jwks_uri: String,
    revocation_endpoint: String,
}

impl OpenAiLogin {
    pub fn new(endpoints: Endpoints, http: HttpClient, store: CredentialStore) -> Self {
        Self {
            endpoints,
            http,
            store,
        }
    }

    pub async fn begin(&self, saved: Option<&LoginTokens>) -> Result<LoginAttempt, ProviderError> {
        let host_id = ensure_host_id(&self.store).await?;
        let pkce = pkce::generate();
        let state = pkce::random_token(32);
        let nonce = pkce::random_token(32);
        let server = CallbackServer::bind().map_err(login)?;
        let redirect_uri = oauth::redirect_uri(server.port());
        let (client_id, id_token_hint, is_new_registration) = match saved {
            Some(tokens) => (
                tokens.client_id.clone(),
                Some(tokens.id_token.clone()),
                false,
            ),
            None => (DYNAMIC_CLIENT.to_owned(), None, true),
        };
        let authorize_url = oauth::authorize_url(
            &self.endpoints,
            &AuthorizeRequest {
                client_id: &client_id,
                host_id: &host_id,
                redirect_uri: &redirect_uri,
                state: &state,
                nonce: &nonce,
                challenge: &pkce.challenge,
                agent_name_hint: if is_new_registration {
                    Some(AGENT_NAME)
                } else {
                    None
                },
                id_token_hint: id_token_hint.as_deref(),
            },
        );
        Ok(LoginAttempt {
            authorize_url,
            server,
            state,
            nonce,
            pkce,
            client_id,
            redirect_uri,
            is_new_registration,
        })
    }

    pub async fn complete(
        &self,
        attempt: LoginAttempt,
        provider_id: &str,
        now: TimestampMs,
    ) -> Result<LoginTokens, ProviderError> {
        let server = attempt.server;
        let callback: Callback = tokio::task::spawn_blocking(move || server.wait(CALLBACK_TIMEOUT))
            .await
            .map_err(login)?
            .map_err(login)?;
        if let Some(error) = callback.error {
            return Err(login(format!("authorization denied: {error}")));
        }
        if callback.state != attempt.state {
            return Err(login("callback state does not match the attempt"));
        }
        let client_id = if attempt.is_new_registration {
            callback
                .client_id
                .clone()
                .ok_or_else(|| login("registration returned no issued client id"))?
        } else {
            if let Some(issued) = &callback.client_id
                && issued != &attempt.client_id
            {
                return Err(login("callback client id does not match the registration"));
            }
            attempt.client_id.clone()
        };

        let form = oauth::exchange_form(
            &client_id,
            &callback.code,
            &attempt.pkce.verifier,
            &attempt.redirect_uri,
            &self.endpoints.resource,
        );
        let (status, body) = self.post_form(&self.endpoints.token, &form).await?;
        if status >= 400 {
            return Err(login(format!(
                "code exchange failed ({status}): {}",
                oauth_error(&body)
            )));
        }
        let tokens = parse_tokens(&body, &client_id, now)?;

        let well_known = self.discover().await?;
        let jwks = jwks::fetch(&self.http, &well_known.jwks_uri).await?;
        let claims: IdClaims = jwks.verify(&tokens.id_token).map_err(login)?;
        id_token::validate_claims(
            &claims,
            &self.endpoints.issuer,
            &client_id,
            &attempt.nonce,
            now.0 / 1000,
        )
        .map_err(login)?;
        if !tokens.scopes.iter().any(|scope| scope == PLAN_SCOPE) {
            return Err(login("ChatGPT plan usage was not granted"));
        }

        self.store
            .put(
                provider_id,
                FLOW_NAME,
                &Credential::Login(tokens.clone()),
                now,
            )
            .await
            .map_err(|error| login(error.to_string()))?;
        Ok(tokens)
    }

    /// Refreshes an expired token set once, rotating the refresh token. A
    /// permanent refresh failure is distinguished from a transport failure.
    pub async fn refresh(
        &self,
        provider_id: &str,
        tokens: &LoginTokens,
        now: TimestampMs,
    ) -> Result<LoginTokens, ProviderError> {
        let form = oauth::refresh_form(
            &tokens.client_id,
            tokens.refresh_token.expose(),
            &self.endpoints.resource,
        );
        let (status, body) = self
            .post_form(&self.endpoints.token, &form)
            .await
            .map_err(|error| ProviderError::refresh_failed(provider_id, error.to_string()))?;
        if status >= 400 {
            let code = oauth_error(&body);
            if is_permanent_refresh_error(&code) {
                return Err(ProviderError::refresh_failed(
                    provider_id,
                    format!("refresh token is no longer usable ({code}); sign in again"),
                ));
            }
            return Err(ProviderError::refresh_failed(
                provider_id,
                format!("refresh failed ({status}): {code}"),
            ));
        }
        let refreshed = parse_tokens(&body, &tokens.client_id, now)
            .map_err(|error| ProviderError::refresh_failed(provider_id, error.to_string()))?;
        self.store
            .put(
                provider_id,
                FLOW_NAME,
                &Credential::Login(refreshed.clone()),
                now,
            )
            .await
            .map_err(|error| ProviderError::refresh_failed(provider_id, error.to_string()))?;
        Ok(refreshed)
    }

    /// Revokes the renewable session and clears the local credential. Remote
    /// revocation is best-effort; the local clear always takes effect.
    pub async fn revoke(
        &self,
        provider_id: &str,
        tokens: &LoginTokens,
    ) -> Result<(), ProviderError> {
        if let Ok(well_known) = self.discover().await {
            let form = oauth::revocation_form(&tokens.client_id, tokens.refresh_token.expose());
            let _ = self.post_form(&well_known.revocation_endpoint, &form).await;
        }
        self.store
            .delete(provider_id, FLOW_NAME)
            .await
            .map_err(|error| login(error.to_string()))?;
        Ok(())
    }

    async fn discover(&self) -> Result<WellKnown, ProviderError> {
        let url = self.endpoints.well_known.clone();
        let http = self.http.clone();
        let response = tokio::task::spawn_blocking(move || http.send(&HttpRequest::get(url)))
            .await
            .map_err(login)?
            .map_err(login)?;
        if response.status >= 400 {
            return Err(login(format!(
                "openid discovery returned {}",
                response.status
            )));
        }
        let value: Value = serde_json::from_str(&response.body).map_err(login)?;
        Ok(WellKnown {
            jwks_uri: value
                .get("jwks_uri")
                .and_then(Value::as_str)
                .ok_or_else(|| login("discovery has no jwks_uri"))?
                .to_owned(),
            revocation_endpoint: value
                .get("revocation_endpoint")
                .and_then(Value::as_str)
                .ok_or_else(|| login("discovery has no revocation_endpoint"))?
                .to_owned(),
        })
    }

    async fn post_form(&self, url: &str, form: &str) -> Result<(u16, String), ProviderError> {
        let request = HttpRequest::post(
            url.to_owned(),
            "application/x-www-form-urlencoded",
            form.to_owned(),
        );
        let http = self.http.clone();
        let response = tokio::task::spawn_blocking(move || http.send(&request))
            .await
            .map_err(login)?
            .map_err(login)?;
        Ok((response.status, response.body))
    }
}

#[async_trait::async_trait]
impl super::LoginFlow for OpenAiLogin {
    fn flow_name(&self) -> &str {
        FLOW_NAME
    }

    async fn refresh(
        &self,
        provider_id: &str,
        tokens: &LoginTokens,
        now: TimestampMs,
    ) -> Result<LoginTokens, ProviderError> {
        OpenAiLogin::refresh(self, provider_id, tokens, now).await
    }
}

fn parse_tokens(
    body: &str,
    client_id: &str,
    now: TimestampMs,
) -> Result<LoginTokens, ProviderError> {
    let value: Value = serde_json::from_str(body).map_err(login)?;
    let field = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_str)
            .ok_or_else(|| login(format!("token response has no {name}")))
            .map(str::to_owned)
    };
    let expires_in = value
        .get("expires_in")
        .and_then(Value::as_i64)
        .unwrap_or(3600);
    let scopes = value
        .get("scope")
        .and_then(Value::as_str)
        .map(|text| text.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();
    Ok(LoginTokens {
        access_token: Secret::new(field("access_token")?),
        refresh_token: Secret::new(field("refresh_token")?),
        id_token: field("id_token")?,
        client_id: client_id.to_owned(),
        expires_at_ms: TimestampMs(now.0 + expires_in * 1000),
        scopes,
    })
}

fn oauth_error(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| body.chars().take(200).collect())
}

fn is_permanent_refresh_error(code: &str) -> bool {
    matches!(
        code,
        "invalid_grant"
            | "invalid_refresh_token"
            | "token_expired"
            | "refresh_token_expired"
            | "refresh_token_invalidated"
            | "refresh_token_reused"
    )
}

fn login(detail: impl std::fmt::Display) -> ProviderError {
    ProviderError::login("openai", detail.to_string())
}
