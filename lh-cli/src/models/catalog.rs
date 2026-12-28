use lh_core::api::models::{
    CatalogFetcher, Credential, CredentialStore, ModelEntry, ProviderDeclaration, ProviderSet,
    Secret, auth_headers,
};
use lh_core::api::storage::TimestampMs;
use rust_i18n::t;
use tokio::task::JoinSet;

#[derive(Clone, Debug)]
pub struct ModelCatalog {
    pub entries: Vec<(String, ModelEntry)>,
    pub providers: Vec<String>,
    pub warnings: Vec<String>,
}

pub async fn load_models(
    fetcher: &CatalogFetcher,
    declaration: &ProviderDeclaration,
    credentials: &CredentialStore,
    now: TimestampMs,
) -> Result<Vec<ModelEntry>, String> {
    let credential = saved_credential(declaration, credentials).await;
    fetch_models(fetcher, declaration, credential.as_ref(), now).await
}

async fn fetch_models(
    fetcher: &CatalogFetcher,
    declaration: &ProviderDeclaration,
    credential: Option<&Credential>,
    now: TimestampMs,
) -> Result<Vec<ModelEntry>, String> {
    let headers = credential.map_or_else(
        || declaration.extra_headers.clone(),
        |credential| auth_headers(declaration, credential),
    );
    fetcher
        .fetch(declaration, headers, now)
        .await
        .map_err(|error| error.to_string())
}

pub async fn load_all_models(
    fetcher: &CatalogFetcher,
    providers: &ProviderSet,
    credentials: &CredentialStore,
    provider_filter: Option<&str>,
    now: TimestampMs,
) -> ModelCatalog {
    let mut declarations: Vec<ProviderDeclaration> = providers
        .declarations()
        .filter(|decl| provider_filter.is_none_or(|wanted| decl.id.eq_ignore_ascii_case(wanted)))
        .cloned()
        .collect();
    declarations.sort_by(|left, right| left.id.cmp(&right.id));

    let loaded_providers: Vec<String> = declarations.iter().map(|decl| decl.id.clone()).collect();
    let mut set = JoinSet::new();
    for (index, declaration) in declarations.into_iter().enumerate() {
        let fetcher = fetcher.clone();
        let credentials = credentials.clone();
        set.spawn(async move {
            let id = declaration.id.clone();
            let credential = saved_credential(&declaration, &credentials).await;
            let result = match &credential {
                Some(known) => fetch_models(&fetcher, &declaration, Some(known), now).await,
                None => Ok(declaration.models),
            };
            (index, id, result)
        });
    }

    let mut ordered = Vec::new();
    while let Some(joined) = set.join_next().await {
        if let Ok(item) = joined {
            ordered.push(item);
        }
    }
    ordered.sort_by_key(|(index, ..)| *index);

    let mut entries = Vec::new();
    let mut warnings = Vec::new();
    for (_, provider_id, result) in ordered {
        match result {
            Ok(models) => {
                for model in models {
                    entries.push((provider_id.clone(), model));
                }
            }
            Err(error) => {
                warnings.push(
                    t!(
                        super::strings::CATALOG_WARNING,
                        provider = provider_id.as_str(),
                        error = error
                    )
                    .to_string(),
                );
            }
        }
    }

    ModelCatalog {
        entries,
        providers: loaded_providers,
        warnings,
    }
}

async fn saved_credential(
    declaration: &ProviderDeclaration,
    credentials: &CredentialStore,
) -> Option<Credential> {
    if declaration.auth.is_none() {
        return Some(Credential::None);
    }
    if let Ok(Some(credential)) = credentials
        .get(&declaration.id, declaration.auth.method_name())
        .await
    {
        return Some(credential);
    }
    let variable = declaration.auth.env_var_name(&declaration.id)?;
    std::env::var(variable)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(|value| Credential::ApiKey {
            api_key: Secret::new(value),
        })
}
