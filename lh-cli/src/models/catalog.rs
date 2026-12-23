use lh_core::api::models::{
    CatalogFetcher, Credential, CredentialStore, ModelEntry, ProviderDeclaration, ProviderSet,
    auth_headers,
};
use lh_core::api::storage::TimestampMs;
use rust_i18n::t;
use tokio::task::JoinSet;

#[derive(Clone, Debug)]
pub struct LoadedModelCatalog {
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
    let headers = resolve_catalog_headers(declaration, credentials).await;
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
) -> LoadedModelCatalog {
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
            let result = load_models(&fetcher, &declaration, &credentials, now).await;
            (index, id, result)
        });
    }

    let mut ordered: Vec<(usize, String, Result<Vec<ModelEntry>, String>)> = Vec::new();
    while let Some(joined) = set.join_next().await {
        if let Ok(item) = joined {
            ordered.push(item);
        }
    }
    ordered.sort_by_key(|(index, _, _)| *index);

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
                        error = error.clone()
                    )
                    .to_string(),
                );
            }
        }
    }

    LoadedModelCatalog {
        entries,
        providers: loaded_providers,
        warnings,
    }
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
    if let Some(env_name) = declaration.auth.env_var_name(&declaration.id)
        && let Ok(env_val) = std::env::var(&env_name)
        && !env_val.trim().is_empty()
    {
        return auth_headers(
            declaration,
            &Credential::ApiKey {
                api_key: lh_core::api::models::Secret::new(env_val),
            },
        );
    }
    declaration.extra_headers.clone()
}
