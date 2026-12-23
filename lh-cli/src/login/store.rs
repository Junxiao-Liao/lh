use lh_core::api::models::{
    Credential, CredentialStore, LoginAttempt, LoginTokens, OpenAiLogin, Secret,
};
use lh_core::api::storage::TimestampMs;

pub async fn store_api_key(
    credentials: &CredentialStore,
    provider_id: &str,
    key: &str,
    now: TimestampMs,
) -> Result<(), String> {
    let credential = Credential::ApiKey {
        api_key: Secret::new(key),
    };
    credentials
        .put(provider_id, "api-key", &credential, now)
        .await
        .map_err(|error| error.to_string())
}

pub async fn remove(
    credentials: &CredentialStore,
    provider_id: &str,
    method: &str,
) -> Result<(), String> {
    credentials
        .delete(provider_id, method)
        .await
        .map_err(|error| error.to_string())
}

pub async fn present(credentials: &CredentialStore, provider_id: &str, method: &str) -> bool {
    matches!(credentials.get(provider_id, method).await, Ok(Some(_)))
}

pub async fn begin_subscription(
    login: &OpenAiLogin,
    saved: Option<&LoginTokens>,
) -> Result<LoginAttempt, String> {
    login.begin(saved).await.map_err(|error| error.to_string())
}

pub async fn complete_subscription(
    login: &OpenAiLogin,
    attempt: LoginAttempt,
    provider_id: &str,
    now: TimestampMs,
) -> Result<(), String> {
    login
        .complete(attempt, provider_id, now)
        .await
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub async fn saved_tokens(
    credentials: &CredentialStore,
    provider_id: &str,
    method: &str,
) -> Option<LoginTokens> {
    match credentials.get(provider_id, method).await {
        Ok(Some(Credential::Login(tokens))) => Some(tokens),
        _ => None,
    }
}
