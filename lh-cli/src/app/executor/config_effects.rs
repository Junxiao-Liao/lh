use lh_core::api::{config::WriteScope, models::ModelReference};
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
) -> Result<Option<String>, String> {
    let mut note = None;
    for (key, value) in entries {
        if key == "theme" {
            note = theme::load_theme(handles.workspace_root(), &value)?.problem;
        }
        handles
            .writer_mut()
            .set(&key, &value, scope, now_ms())
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(note)
}

async fn reset_keys(
    handles: &mut Handles,
    keys: &[String],
    scope: WriteScope,
) -> Result<Option<String>, String> {
    for key in keys {
        handles
            .writer_mut()
            .reset(key, scope)
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(None)
}

fn report_write(
    state: &mut AppState,
    handles: &mut Handles,
    keys: &[String],
    scope: WriteScope,
    result: Result<Option<String>, String>,
) {
    refresh_config_state(state, handles);
    let configuration = handles.writer().configuration();
    let project_decides = scope == WriteScope::Global
        && keys
            .iter()
            .any(|key| configuration.source(key) == Some(WriteScope::Project));
    let other_value_shown = project_decides.then(|| t!("config.project_value_decides").to_string());
    let _ = handles.engine_tx.send(EngineMessage::ConfigWritten(
        result.map(|note| note.or(other_value_shown)),
    ));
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

async fn save_and_use_model(
    session: &str,
    reference: &str,
    scope: WriteScope,
    handles: &mut Handles,
) -> Result<(), String> {
    let provider = match ModelReference::parse(reference) {
        Some(parsed) if handles.bridges.contains_key(session) => Some(
            handles
                .runtime
                .provider_factory()
                .resolve(&parsed)
                .map_err(|error| error.to_string())?
                .provider,
        ),
        _ => None,
    };
    handles
        .writer_mut()
        .set("model", reference, scope, now_ms())
        .await
        .map_err(|error| error.to_string())?;
    match (handles.bridges.get(session), provider) {
        (Some(bridge), Some(provider)) => bridge.switch_model(provider, reference).await,
        _ => Ok(()),
    }
}

async fn set_model(
    session: String,
    reference: String,
    scope: WriteScope,
    state: &mut AppState,
    handles: &mut Handles,
) {
    let result = save_and_use_model(&session, &reference, scope, handles).await;
    if result.is_ok() {
        refresh_config_state(state, handles);
        handles.default_model = Some(reference.clone());
        if let Some(session_state) = state.sessions.get_mut(&session) {
            session_state.model.clone_from(&reference);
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
