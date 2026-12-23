use lh_core::api::config::WriteScope;
use rust_i18n::t;

use crate::{
    app::{
        config_sync::{refresh_config_state, write_config_key},
        effect::Effect,
        session_open::spawn_session_open,
        state::{AppState, EngineMessage, PendingSessionAction, ToastKind},
    },
    config,
    engine::now_ms,
    startup::Handles,
};

pub(super) async fn execute(effect: Effect, state: &mut AppState, handles: &mut Handles) {
    match effect {
        Effect::WriteConfig { key, value, scope } => {
            let workspace_root = handles.workspace_root().to_path_buf();
            let result = write_config_key(
                handles.writer_mut(),
                &workspace_root,
                &key,
                &value,
                scope,
                now_ms(),
            )
            .await;
            refresh_config_state(state, handles);
            let _ = handles.engine_tx.send(EngineMessage::ConfigWritten(result));
        }
        Effect::WriteConfigMany { entries, scope } => {
            let workspace_root = handles.workspace_root().to_path_buf();
            let mut result = Ok(t!(
                "config.saved_many",
                count = entries.len(),
                scope = scope.as_str()
            )
            .to_string());
            for (key, value) in entries {
                if let Err(error) = write_config_key(
                    handles.writer_mut(),
                    &workspace_root,
                    &key,
                    &value,
                    scope,
                    now_ms(),
                )
                .await
                {
                    result = Err(error);
                    break;
                }
            }
            refresh_config_state(state, handles);
            let _ = handles.engine_tx.send(EngineMessage::ConfigWritten(result));
        }
        Effect::WriteSetting { key, value, scope } => {
            if let Err(error) = handles
                .writer_mut()
                .set(&key, &value, scope, now_ms())
                .await
            {
                state.set_toast(error.to_string(), ToastKind::Error);
            }
            refresh_config_state(state, handles);
        }
        Effect::WriteSettingMany { entries, scope } => {
            for (key, value) in entries {
                if let Err(error) = handles
                    .writer_mut()
                    .set(&key, &value, scope, now_ms())
                    .await
                {
                    state.set_toast(error.to_string(), ToastKind::Error);
                    break;
                }
            }
            refresh_config_state(state, handles);
        }
        Effect::ResetSettingMany { keys, scope } => {
            for key in keys {
                if let Err(error) = handles.writer_mut().reset(&key, scope).await {
                    state.set_toast(error.to_string(), ToastKind::Error);
                    break;
                }
            }
            refresh_config_state(state, handles);
        }
        Effect::ResetConfig { key, scope } => {
            let result = handles
                .writer_mut()
                .reset(&key, scope)
                .await
                .map(|_| t!("config.saved", key = key.as_str(), scope = scope.as_str()).to_string())
                .map_err(|error| error.to_string());
            refresh_config_state(state, handles);
            let _ = handles.engine_tx.send(EngineMessage::ConfigWritten(result));
        }
        Effect::ResetConfigMany { keys, scope } => {
            let mut result = Ok(t!(
                "config.removed_many",
                count = keys.len(),
                scope = scope.as_str()
            )
            .to_string());
            for key in keys {
                if let Err(error) = handles.writer_mut().reset(&key, scope).await {
                    result = Err(error.to_string());
                    break;
                }
            }
            refresh_config_state(state, handles);
            let _ = handles.engine_tx.send(EngineMessage::ConfigWritten(result));
        }
        Effect::SetModelProtocol {
            model_ref,
            protocol,
            scope,
        } => set_model_protocol(handles, model_ref, protocol, scope),
        Effect::ClearModelProtocol { model_ref, scope } => {
            clear_model_protocol(handles, model_ref, scope);
        }
        Effect::RevokeGrant(entry) => revoke_grant(handles, state, entry),
        Effect::SetModel {
            session,
            reference,
            scope,
        } => set_model(session, reference, scope, state, handles).await,
        Effect::ApplyExtensionConfig(apply) => {
            apply_extension_config(apply, state, handles).await;
        }
        Effect::ReloadExtensions => reload_extensions(state, handles).await,
        _ => {}
    }
}

fn set_model_protocol(
    handles: &Handles,
    model_ref: String,
    protocol: lh_core::api::models::WireProtocol,
    scope: WriteScope,
) {
    let store = handles.model_protocols().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = store
            .set(scope, &model_ref, protocol, now_ms())
            .await
            .map(|_| {
                t!(
                    "config.protocol_set",
                    model = model_ref.clone(),
                    protocol = protocol.as_str(),
                    scope = scope.as_str()
                )
                .to_string()
            })
            .map_err(|error| error.to_string());
        let _ = tx.send(EngineMessage::ConfigWritten(result));
    });
}

fn clear_model_protocol(handles: &Handles, model_ref: String, scope: WriteScope) {
    let store = handles.model_protocols().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = store
            .clear(scope, &model_ref)
            .await
            .map(|_| {
                t!(
                    "config.protocol_cleared",
                    model = model_ref.clone(),
                    scope = scope.as_str()
                )
                .to_string()
            })
            .map_err(|error| error.to_string());
        let _ = tx.send(EngineMessage::ConfigWritten(result));
    });
}

fn revoke_grant(handles: &Handles, state: &AppState, entry: config::GrantEntry) {
    let session_grants = handles
        .bridges
        .get(&state.active_id)
        .map(|bridge| bridge.runner().session_grants());
    let project_grants = handles.project_grants().clone();
    let project_trust = handles.project_trust().clone();
    let tx = handles.engine_tx.clone();
    tokio::spawn(async move {
        let result = config::revoke_grant(
            &project_grants,
            &project_trust,
            session_grants.as_ref(),
            &entry,
        )
        .await;
        let _ = tx.send(EngineMessage::GrantRevoked(result));
    });
}

async fn set_model(
    session: String,
    reference: String,
    scope: WriteScope,
    state: &mut AppState,
    handles: &mut Handles,
) {
    let previous_provider = handles
        .default_model
        .as_deref()
        .and_then(|m| m.split('/').next())
        .unwrap_or("")
        .to_owned();
    let next_provider = reference.split('/').next().unwrap_or("").to_owned();
    let provider_changed = !previous_provider.is_empty() && previous_provider != next_provider;
    let config_res = handles
        .writer_mut()
        .set("model", &reference, scope, now_ms())
        .await
        .map_err(|error| error.to_string());
    let session_res = if provider_changed {
        if let Some(old_bridge) = handles.bridges.remove(&session) {
            tokio::spawn(async move {
                old_bridge.close().await;
            });
        }
        Ok(())
    } else {
        match handles.bridges.get(&session) {
            Some(bridge) => bridge
                .runner()
                .set_model(&reference, now_ms())
                .await
                .map_err(|error| error.to_string()),
            None => Ok(()),
        }
    };
    let result = config_res.and(session_res);
    if result.is_ok() {
        refresh_config_state(state, handles);
        handles.default_model = Some(reference.clone());
        state.current_provider = next_provider;
        if let Some(session_state) = state.sessions.get_mut(&session) {
            session_state.model = reference.clone();
        }
        let catalog_store = handles.catalog_store().clone();
        let tx = handles.engine_tx.clone();
        let target_session = session.clone();
        let target_ref = reference.clone();
        tokio::spawn(async move {
            let window = crate::startup::lookup_cached_window(&catalog_store, &target_ref).await;
            let _ = tx.send(EngineMessage::ModelWindowLoaded {
                session: target_session,
                window,
            });
        });
    }
    let _ = handles.engine_tx.send(EngineMessage::ModelSet {
        reference,
        scope,
        result,
    });
}

async fn apply_extension_config(
    apply: config::ExtensionConfigApply,
    state: &mut AppState,
    handles: &mut Handles,
) {
    let now = now_ms();
    let mut error_message: Option<String> = None;
    let has_mutations =
        apply.write_enabled || !apply.config_changes.is_empty() || !apply.secret_changes.is_empty();
    for (key, value) in apply.config_changes {
        let full_key = lh_core::api::extensions::extension_config_key_name(&apply.name, &key);
        let result = match value {
            Some(text) => {
                handles
                    .writer_mut()
                    .set(&full_key, &text, apply.scope, now)
                    .await
            }
            None => handles.writer_mut().reset(&full_key, apply.scope).await,
        };
        if let Err(error) = result {
            error_message = Some(error.to_string());
            break;
        }
    }
    if error_message.is_none() {
        let provider_id = lh_core::api::extensions::extension_secret_provider_id(&apply.name);
        for (secret_name, secret_value) in apply.secret_changes {
            let credential = lh_core::api::models::Credential::ApiKey {
                api_key: lh_core::api::models::Secret::new(secret_value),
            };
            if let Err(error) = handles
                .credentials()
                .put(&provider_id, &secret_name, &credential, now)
                .await
            {
                error_message = Some(error.to_string());
                break;
            }
        }
    }
    if error_message.is_none()
        && apply.write_enabled
        && let Err(error) = handles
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
    {
        error_message = Some(error.to_string());
    }
    if let Some(detail) = error_message {
        let message = t!(
            "config.ext_apply_failed",
            name = apply.name.as_str(),
            detail = detail.as_str()
        )
        .to_string();
        let _ = handles
            .engine_tx
            .send(EngineMessage::ConfigWritten(Err(message)));
        return;
    }
    if has_mutations && let Err(error) = reload_after_extension_apply(state, handles).await {
        refresh_config_state(state, handles);
        let _ = handles
            .engine_tx
            .send(EngineMessage::ConfigWritten(Err(error)));
        return;
    }
    let message = match apply.validation_warning {
        Some(warning) => t!(
            "config.ext_applied_with_warning",
            name = apply.name.as_str(),
            scope = apply.scope.as_str(),
            warning = warning.as_str()
        )
        .to_string(),
        None => t!(
            "config.ext_applied",
            name = apply.name.as_str(),
            scope = apply.scope.as_str()
        )
        .to_string(),
    };
    let _ = handles
        .engine_tx
        .send(EngineMessage::ConfigWritten(Ok(message)));
}

async fn reload_after_extension_apply(
    state: &mut AppState,
    handles: &mut Handles,
) -> Result<(), String> {
    let root_id = state.root_session_id().to_owned();
    let active_id = state
        .sessions
        .get(&root_id)
        .filter(|session| !session.read_only)
        .map(|_| root_id.clone());
    let had_active_bridge = handles.bridges.contains_key(&root_id);
    let report = handles.reload_extensions().await?;
    state.providers = report.provider_choices;
    state.extensions = handles.loaded_extensions.clone();
    refresh_config_state(state, handles);
    if had_active_bridge
        && active_id.is_some()
        && let Err(error) = spawn_session_open(&root_id, PendingSessionAction::Reloaded, handles)
    {
        state.set_toast(error, ToastKind::Error);
    }
    Ok(())
}

async fn reload_extensions(state: &mut AppState, handles: &mut Handles) {
    crate::app::background::spawn_refresh_skills(handles);
    let root_id = state.root_session_id().to_owned();
    let active_id = state
        .sessions
        .get(&root_id)
        .filter(|session| !session.read_only)
        .map(|_| root_id.clone());
    let had_active_bridge = handles.bridges.contains_key(&root_id);
    match handles.reload_extensions().await {
        Ok(report) => {
            state.providers = report.provider_choices;
            state.extensions = handles.loaded_extensions.clone();
            if let Some(session) = state.active_session_mut() {
                for error in report.errors {
                    session.transcript.push_local_system(error);
                }
            }
            state.set_toast(
                t!(
                    "app.reloaded",
                    extensions = report.extension_count,
                    providers = report.provider_count
                ),
                ToastKind::Success,
            );
            if had_active_bridge
                && active_id.is_some()
                && let Err(error) =
                    spawn_session_open(&root_id, PendingSessionAction::Reloaded, handles)
            {
                state.set_toast(error, ToastKind::Error);
            }
        }
        Err(error) => {
            state.set_toast(
                t!("app.reload_failed", detail = error.as_str()),
                ToastKind::Error,
            );
        }
    }
}
