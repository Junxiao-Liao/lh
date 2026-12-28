use crate::{
    app::state::EngineMessage,
    engine::now_ms,
    login::{self, ProviderConnection},
    models,
    startup::Handles,
};

pub fn spawn_load_models(handles: &Handles, provider_filter: Option<String>) {
    let fetcher = handles.catalog().clone();
    let providers = handles.providers().clone();
    let credentials = handles.credentials().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let catalog = models::load_all_models(
            &fetcher,
            &providers,
            &credentials,
            provider_filter.as_deref(),
            now_ms(),
        )
        .await;
        let _ = tx.send(EngineMessage::ModelsLoaded(catalog));
    });
}

pub fn spawn_store_api_key(handles: &Handles, provider: String, key: String) {
    let credentials = handles.credentials().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = login::store_api_key(&credentials, &provider, &key, now_ms()).await;
        let _ = tx.send(EngineMessage::CredentialStored { provider, result });
    });
}

pub fn spawn_remove_credential(handles: &Handles, provider: String, method: String) {
    let credentials = handles.credentials().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = login::remove(&credentials, &provider, &method).await;
        let _ = tx.send(EngineMessage::CredentialRemoved { provider, result });
    });
}

pub fn spawn_refresh_providers(handles: &Handles) {
    let declarations: Vec<lh_core::api::models::ProviderDeclaration> =
        handles.providers().declarations().cloned().collect();
    let credentials = handles.credentials().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let choices = resolve_provider_choices(&declarations, &credentials).await;
        let _ = tx.send(EngineMessage::ProvidersRefreshed(choices));
    });
}

pub async fn resolve_provider_choices(
    declarations: &[lh_core::api::models::ProviderDeclaration],
    credentials: &lh_core::api::models::CredentialStore,
) -> Vec<crate::login::ProviderChoice> {
    let mut choices = Vec::with_capacity(declarations.len());
    for declaration in declarations {
        let method = declaration.auth.method_name().to_owned();
        let stored = login::present(credentials, &declaration.id, &method).await;
        let environment_variable = declaration
            .auth
            .env_var_name(&declaration.id)
            .filter(|name| std::env::var(name).is_ok_and(|value| !value.trim().is_empty()));
        let connection = match environment_variable {
            _ if declaration.auth.is_none() => ProviderConnection::NotNeeded,
            _ if stored => ProviderConnection::Saved,
            Some(name) => ProviderConnection::FromEnvironment(name),
            None => ProviderConnection::Missing,
        };
        choices.push(crate::login::ProviderChoice {
            id: declaration.id.clone(),
            display_name: declaration.display_name.clone(),
            method,
            key_page: declaration.key_page.clone(),
            is_login: declaration.auth.is_login(),
            connection,
        });
    }
    choices.sort_by(|left, right| left.id.cmp(&right.id));
    choices
}
