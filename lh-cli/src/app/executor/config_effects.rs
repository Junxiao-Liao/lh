use lh_core::api::config::WriteScope;
use rust_i18n::t;

use crate::{
    app::{
        background,
        config_sync::refresh_config_state,
        effect::Effect,
        state::{AppState, EngineMessage},
    },
    config,
    engine::now_ms,
    startup::Handles,
    theme,
};

pub(super) async fn execute(effect: Effect, state: &mut AppState, handles: &mut Handles) {
    match effect {
        Effect::WriteConfig { entries, scope } => {
            let keys: Vec<String> = entries.iter().map(|(key, _)| key.clone()).collect();
            let result = write_entries(handles, entries, scope).await;
            report_write(state, handles, &keys, scope, result);
        }
        Effect::ResetConfig { keys, scope } => {
            let result = reset_keys(handles, &keys, scope).await;
            report_write(state, handles, &keys, scope, result);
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
        _ => {}
    }
}

async fn write_entries(
    handles: &mut Handles,
    entries: Vec<(String, String)>,
    scope: WriteScope,
) -> Result<(), String> {
    for (key, value) in entries {
        if key == "theme" {
            theme::load_theme(handles.workspace_root(), &value)?;
        }
        handles
            .writer_mut()
            .set(&key, &value, scope, now_ms())
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

async fn reset_keys(
    handles: &mut Handles,
    keys: &[String],
    scope: WriteScope,
) -> Result<(), String> {
    for key in keys {
        handles
            .writer_mut()
            .reset(key, scope)
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn report_write(
    state: &mut AppState,
    handles: &mut Handles,
    keys: &[String],
    scope: WriteScope,
    result: Result<(), String>,
) {
    refresh_config_state(state, handles);
    let configuration = handles.writer().configuration();
    let project_decides = scope == WriteScope::Global
        && keys
            .iter()
            .any(|key| configuration.source(key) == Some(WriteScope::Project));
    let note = project_decides.then(|| t!("config.project_value_decides").to_string());
    let _ = handles
        .engine_tx
        .send(EngineMessage::ConfigWritten(result.map(|()| note)));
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
            .map(|_| None)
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
            .map(|_| None)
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
        if let Some(session_state) = state.sessions.get_mut(&session) {
            session_state.model = reference.clone();
            session_state.effort_levels.clear();
        }
        background::spawn_measure_context(handles, session, reference.clone());
    }
    let _ = handles.engine_tx.send(EngineMessage::ModelSet {
        reference,
        scope,
        result,
    });
}
