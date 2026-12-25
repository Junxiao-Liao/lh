use lh_core::api::mcp::McpServerSecrets;
use rust_i18n::t;

use crate::{
    app::{
        background,
        config_sync::refresh_config_state,
        effect::Effect,
        engine_reply::show_config_write_result,
        session_open::spawn_session_open,
        state::{AppState, Overlay, PendingSessionAction, ToastKind},
    },
    config::{ExtensionConfigApply, McpServerChange},
    engine::{SessionBridge, now_ms},
    startup::{Handles, ReloadReport},
};

pub(super) async fn execute(effect: Effect, state: &mut AppState, handles: &mut Handles) {
    match effect {
        Effect::ApplyExtensionConfig(apply) => {
            let has_warning = apply.validation_warning.is_some();
            let result = Box::pin(apply_extension_config(apply, state, handles)).await;
            show_config_write_result(state, result);
            if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
                surface.message_is_error |= has_warning;
            }
            background::spawn_load_config(handles, state, None);
        }
        Effect::ReloadExtensions if session_work_is_running(state, handles) => {
            handles.extension_reload_pending = true;
            state.set_toast(t!("app.reload_waits_for_work"), ToastKind::Info);
        }
        Effect::ReloadExtensions => Box::pin(reload_and_report(state, handles)).await,
        _ => {}
    }
}

pub(in crate::app) async fn run_pending_extension_reload(
    state: &mut AppState,
    handles: &mut Handles,
) {
    if !handles.extension_reload_pending || session_work_is_running(state, handles) {
        return;
    }
    Box::pin(reload_and_report(state, handles)).await;
    background::spawn_load_config(handles, state, None);
}

fn session_work_is_running(state: &AppState, handles: &Handles) -> bool {
    state.switching_busy()
        || state
            .sessions
            .values()
            .any(|session| session.running_compactions > 0)
        || state
            .overlay_stack
            .iter()
            .any(|overlay| matches!(overlay, Overlay::Btw(question) if question.pending))
        || !handles.submits_during_reopen.is_empty()
        || handles.bridges.values().any(SessionBridge::is_turn_running)
}

async fn apply_extension_config(
    apply: ExtensionConfigApply,
    state: &mut AppState,
    handles: &mut Handles,
) -> Result<String, String> {
    let name = apply.name.as_str();
    let scope = apply.scope.as_str();
    let has_changes = apply.has_changes();
    save_extension_changes(&apply, handles)
        .await
        .map_err(|detail| {
            t!(
                "config.ext_apply_failed",
                name = name,
                detail = detail.as_str()
            )
            .to_string()
        })?;
    let waits_for_work = has_changes && session_work_is_running(state, handles);
    if waits_for_work {
        handles.extension_reload_pending = true;
        handles.refresh_saved_activation(name).await;
        refresh_config_state(state, handles);
    } else if has_changes {
        let reloaded = Box::pin(reload_extensions(state, handles)).await;
        refresh_config_state(state, handles);
        reloaded?;
    }
    let outcome = if waits_for_work {
        t!("config.ext_saved_until_idle", name = name, scope = scope)
    } else {
        t!("config.ext_applied", name = name, scope = scope)
    }
    .to_string();
    Ok(match apply.validation_warning {
        Some(warning) if !has_changes => warning,
        Some(warning) => t!(
            "config.ext_applied_with_warning",
            outcome = outcome.as_str(),
            warning = warning.as_str()
        )
        .to_string(),
        None => outcome,
    })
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

async fn reload_extensions(
    state: &mut AppState,
    handles: &mut Handles,
) -> Result<ReloadReport, String> {
    let root_id = state.root_session_id().to_owned();
    let reopens_session = handles.bridges.contains_key(&root_id)
        && state
            .sessions
            .get(&root_id)
            .is_some_and(|session| !session.read_only);
    let report = Box::pin(handles.reload_extensions()).await?;
    state.providers = report.provider_choices.clone();
    state.extensions = handles.loaded_extensions.clone();
    if let Some(session) = state.sessions.get_mut(&root_id) {
        for error in &report.errors {
            session.transcript.push_local_system(error.clone());
        }
    }
    if reopens_session {
        spawn_session_open(&root_id, PendingSessionAction::Reloaded, handles)?;
        handles.submits_during_reopen.insert(root_id, Vec::new());
    }
    Ok(report)
}

async fn reload_and_report(state: &mut AppState, handles: &mut Handles) {
    background::spawn_refresh_skills(handles);
    let (text, kind) = match Box::pin(reload_extensions(state, handles)).await {
        Ok(report) => (
            t!(
                "app.reloaded",
                extensions = report.extension_count,
                providers = report.provider_count
            ),
            ToastKind::Success,
        ),
        Err(error) => (
            t!("app.reload_failed", detail = error.as_str()),
            ToastKind::Error,
        ),
    };
    if let Some(Overlay::Config(surface)) = state.active_overlay_mut() {
        surface.message = Some(text.to_string());
        surface.message_is_error = kind == ToastKind::Error;
    }
    state.set_toast(text, kind);
}
