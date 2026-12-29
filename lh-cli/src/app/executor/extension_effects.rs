use lh_core::api::mcp::McpServerSecrets;
use rust_i18n::t;

use crate::{
    app::{
        background,
        config_sync::refresh_config_state,
        effect::Effect,
        engine_reply::show_config_message,
        event::ExtensionsReloaded,
        session_open::spawn_session_open_after,
        state::{AppState, EngineMessage, Overlay, PendingSessionAction, ToastKind},
    },
    config::{ExtensionConfigApply, McpServerChange},
    engine::{SessionBridge, now_ms},
    startup::{Handles, LoadedRuntime, ReloadReport},
};

type ShownResult = (String, ToastKind);

pub(super) async fn execute(effect: Effect, state: &mut AppState, handles: &mut Handles) {
    match effect {
        Effect::ApplyExtensionConfig(apply) => {
            Box::pin(apply_extension_config(apply, state, handles)).await;
            background::spawn_load_config(handles, state, None);
        }
        Effect::ReloadExtensions => reload_when_idle(None, state, handles),
        _ => {}
    }
}

pub(in crate::app) fn run_pending_extension_reload(state: &mut AppState, handles: &mut Handles) {
    if handles.extension_reload_pending && !must_wait_to_reload(state, handles) {
        start_reload(None, state, handles);
    }
}

fn must_wait_to_reload(state: &AppState, handles: &Handles) -> bool {
    handles.extension_reload_running || session_work_is_running(state, handles)
}

fn session_work_is_running(state: &AppState, handles: &Handles) -> bool {
    state.running_work().is_some()
        || state
            .sessions
            .values()
            .any(|session| session.active_slash_runs > 0)
        || state
            .overlay_stack
            .iter()
            .any(|overlay| matches!(overlay, Overlay::Btw(question) if question.pending))
        || !handles.actions_after_open.is_empty()
        || handles.bridges.values().any(SessionBridge::is_turn_running)
}

async fn apply_extension_config(
    apply: ExtensionConfigApply,
    state: &mut AppState,
    handles: &mut Handles,
) {
    let name = apply.name.as_str();
    let scope = apply.scope.as_str();
    let has_changes = apply.has_changes();
    if let Err(detail) = save_extension_changes(&apply, handles).await {
        let message = t!(
            "config.ext_apply_failed",
            name = name,
            detail = detail.as_str()
        );
        show_config_message(state, message.to_string(), ToastKind::Error);
        return;
    }
    let waits = has_changes && must_wait_to_reload(state, handles);
    let outcome = if waits {
        t!("config.ext_saved_until_idle", name = name, scope = scope)
    } else {
        t!("config.ext_applied", name = name, scope = scope)
    }
    .to_string();
    let shown = match apply.validation_warning {
        Some(warning) if !has_changes => (warning, ToastKind::Warning),
        Some(warning) => {
            let both = t!(
                "config.ext_applied_with_warning",
                outcome = outcome.as_str(),
                warning = warning.as_str()
            );
            (both.to_string(), ToastKind::Warning)
        }
        None => (outcome, ToastKind::Success),
    };
    if !has_changes {
        show_config_message(state, shown.0, shown.1);
        return;
    }
    handles.refresh_saved_activation(name).await;
    refresh_config_state(state, handles);
    reload_when_idle(Some(shown), state, handles);
}

fn reload_when_idle(applied: Option<ShownResult>, state: &mut AppState, handles: &mut Handles) {
    if must_wait_to_reload(state, handles) {
        handles.extension_reload_pending = true;
        let (message, kind) = applied.unwrap_or_else(reload_waits_message);
        show_config_message(state, message, kind);
    } else {
        start_reload(applied, state, handles);
    }
}

fn reload_waits_message() -> ShownResult {
    (
        t!("app.reload_waits_for_work").into_owned(),
        ToastKind::Info,
    )
}

fn start_reload(applied: Option<ShownResult>, state: &mut AppState, handles: &mut Handles) {
    handles.extension_reload_pending = false;
    handles.extension_reload_running = true;
    background::spawn_refresh_skills(handles);
    show_config_message(state, t!("app.reloading").into_owned(), ToastKind::Info);
    let loading = Box::pin(handles.load_runtime_again());
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = loading.await;
        let reloaded = Box::new(ExtensionsReloaded { result, applied });
        let _ = tx.send(EngineMessage::ExtensionsReloaded(reloaded));
    });
}

pub(in crate::app) fn finish_extension_reload(
    reloaded: ExtensionsReloaded,
    state: &mut AppState,
    handles: &mut Handles,
) {
    handles.extension_reload_running = false;
    if handles.extension_reload_pending || session_work_is_running(state, handles) {
        handles.extension_reload_pending = true;
        if session_work_is_running(state, handles) {
            let (message, kind) = reload_waits_message();
            show_config_message(state, message, kind);
        }
        return;
    }
    let ExtensionsReloaded { result, applied } = reloaded;
    let (message, kind) = match result.and_then(|loaded| use_loaded(loaded, state, handles)) {
        Ok(reloaded) => applied.unwrap_or((reloaded, ToastKind::Success)),
        Err(error) => (
            t!("app.reload_failed", detail = error.as_str()).into_owned(),
            ToastKind::Error,
        ),
    };
    refresh_config_state(state, handles);
    show_config_message(state, message, kind);
    background::spawn_load_config(handles, state, None);
}

fn use_loaded(
    loaded: LoadedRuntime,
    state: &mut AppState,
    handles: &mut Handles,
) -> Result<String, String> {
    let root_id = state.root_session_id().to_owned();
    let reopens_session = handles.bridges.contains_key(&root_id)
        && state
            .sessions
            .get(&root_id)
            .is_some_and(|session| !session.read_only);
    let ReloadReport {
        extension_count,
        errors,
        provider_choices,
    } = handles.use_runtime(loaded);
    let message = t!(
        "app.reloaded",
        extensions = extension_count,
        providers = provider_choices.len()
    )
    .into_owned();
    state.providers = provider_choices;
    if let Some(session) = state.sessions.get_mut(&root_id) {
        for error in errors {
            session.transcript.push_error(error);
        }
    }
    let bridges = std::mem::take(&mut handles.bridges);
    let closing = async move {
        for bridge in bridges.into_values() {
            bridge.close().await;
        }
    };
    if reopens_session {
        spawn_session_open_after(closing, &root_id, PendingSessionAction::Reloaded, handles)?;
    } else {
        tokio::spawn(closing);
    }
    Ok(message)
}

async fn save_extension_changes(
    apply: &ExtensionConfigApply,
    handles: &mut Handles,
) -> Result<(), String> {
    let now = now_ms();
    for (key, value) in &apply.config_changes {
        let full_key = lh_core::api::extensions::extension_config_key_name(&apply.name, key);
        let writer = handles.writer_mut();
        match value {
            Some(text) => writer.set(&full_key, text, apply.scope, now).await,
            None => writer.reset(&full_key, apply.scope).await,
        }
        .map_err(|error| error.to_string())?;
    }
    let provider_id = lh_core::api::extensions::extension_secret_provider_id(&apply.name);
    for (secret_name, secret_value) in &apply.secret_changes {
        let credential = lh_core::api::models::Credential::ApiKey {
            api_key: lh_core::api::models::Secret::new(secret_value.clone()),
        };
        handles
            .credentials()
            .put(&provider_id, secret_name, &credential, now)
            .await
            .map_err(|error| error.to_string())?;
    }
    for change in &apply.mcp_server_changes {
        let servers = handles.runtime.mcp_servers();
        match change {
            McpServerChange::Remove { scope, name } => {
                servers.remove(*scope, name).await.map(|_| ())
            }
            McpServerChange::Put(config) => servers.put(config.scope, config, now).await,
        }
        .map_err(|error| error.to_string())?;
    }
    let server_secrets = McpServerSecrets::new(handles.credentials().clone());
    for change in &apply.mcp_server_changes {
        if let McpServerChange::Remove { scope, name } = change {
            server_secrets
                .clean_up_after_server_removal(handles.runtime.mcp_servers(), name, *scope)
                .await
                .map_err(|error| error.to_string())?;
        }
    }
    if apply.write_enabled {
        handles
            .runtime
            .extension_state()
            .set(
                apply.scope,
                &apply.name,
                apply.enabled,
                apply.source_kind,
                now,
            )
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}
