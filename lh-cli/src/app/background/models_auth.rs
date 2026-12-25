use lh_core::api::config::WriteScope;

use crate::{
    app::state::EngineMessage,
    engine::now_ms,
    login,
    models::{self, ModelPickerTarget, ModelSlot},
    startup::Handles,
};

pub fn spawn_load_models(
    handles: &Handles,
    target: ModelPickerTarget,
    provider_filter: Option<String>,
    scope: WriteScope,
    focus_effort: bool,
) {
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
        let _ = tx.send(EngineMessage::ModelsLoaded {
            target,
            scope,
            focus_effort,
            catalog,
        });
    });
}

pub fn spawn_load_model_window(handles: &Handles, session: &str, model: &str) {
    let catalog_store = handles.catalog_store().clone();
    let providers = handles.providers().clone();
    let tx = handles.engine_tx.clone();
    let session = session.to_owned();
    let model = model.to_owned();
    tokio::spawn(async move {
        let entry = providers.find_model(&catalog_store, &model).await;
        let _ = tx.send(EngineMessage::ModelWindowLoaded {
            session,
            model,
            window: entry.and_then(|entry| entry.context_window),
        });
    });
}

pub fn spawn_load_config_model_slot(handles: &Handles, slot: ModelSlot, scope: WriteScope) {
    let fetcher = handles.catalog().clone();
    let providers = handles.providers().clone();
    let credentials = handles.credentials().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let catalog =
            models::load_all_models(&fetcher, &providers, &credentials, None, now_ms()).await;
        let _ = tx.send(EngineMessage::ConfigModelSlotLoaded {
            slot,
            scope,
            catalog,
        });
    });
}

pub fn spawn_load_onboarding_models(handles: &Handles, scope: WriteScope) {
    let fetcher = handles.catalog().clone();
    let providers = handles.providers().clone();
    let credentials = handles.credentials().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let catalog =
            models::load_all_models(&fetcher, &providers, &credentials, None, now_ms()).await;
        let _ = tx.send(EngineMessage::OnboardingModelsLoaded { scope, catalog });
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
        let env_set = declaration
            .auth
            .env_var_name(&declaration.id)
            .is_some_and(|name| std::env::var(&name).is_ok_and(|val| !val.trim().is_empty()));
        choices.push(crate::login::ProviderChoice {
            id: declaration.id.clone(),
            method,
            is_login: declaration.auth.is_login(),
            configured: declaration.auth.is_none() || stored || env_set,
            auth_is_none: declaration.auth.is_none(),
        });
    }
    choices.sort_by(|left, right| left.id.cmp(&right.id));
    choices
}
