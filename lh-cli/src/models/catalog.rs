//! Catalog loading for the model selector: fetch with the stored credential,
//! falling back to the cache when the network is unavailable (core owns that
//! fallback). An unreachable catalog with no cache is an actionable error.

use lh_core::{
    CatalogFetcher, Credential, CredentialStore, ModelEntry, ProviderDeclaration, TimestampMs,
};

pub async fn load_models(
    fetcher: &CatalogFetcher,
    declaration: &ProviderDeclaration,
    credentials: &CredentialStore,
    now: TimestampMs,
) -> Result<Vec<ModelEntry>, String> {
    let headers = auth_headers(credentials, &declaration.id).await;
    fetcher
        .fetch(declaration, headers, now)
        .await
        .map_err(|error| error.to_string())
}

async fn auth_headers(credentials: &CredentialStore, provider_id: &str) -> Vec<(String, String)> {
    if let Ok(Some(Credential::ApiKey { api_key })) = credentials.get(provider_id, "api-key").await {
        vec![("Authorization".to_owned(), format!("Bearer {}", api_key.expose()))]
    } else {
        Vec::new()
    }
}