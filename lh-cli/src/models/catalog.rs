use lh_core::{
    CatalogFetcher, Credential, CredentialStore, ModelEntry, ProviderDeclaration, TimestampMs,
    auth_headers,
};

pub async fn load_models(
    fetcher: &CatalogFetcher,
    declaration: &ProviderDeclaration,
    credentials: &CredentialStore,
    now: TimestampMs,
) -> Result<Vec<ModelEntry>, String> {
    let headers = resolve_catalog_headers(declaration, credentials).await;
    fetcher
        .fetch(declaration, headers, now)
        .await
        .map_err(|error| error.to_string())
}

async fn resolve_catalog_headers(
    declaration: &ProviderDeclaration,
    credentials: &CredentialStore,
) -> Vec<(String, String)> {
    if declaration.auth.is_none() {
        return auth_headers(declaration, &Credential::None);
    }
    if let Ok(Some(credential)) = credentials
        .get(&declaration.id, declaration.auth.method_name())
        .await
    {
        return auth_headers(declaration, &credential);
    }
    declaration.extra_headers.clone()
}
