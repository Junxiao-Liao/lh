mod auth_ext_effects;
mod config_effects;
mod extension_effects;
mod session_effects;
mod workflow_effects;

pub(super) use extension_effects::run_pending_extension_reload;

use super::{
    background,
    effect::Effect,
    session_open::{spawn_export_transcript, spawn_open_read_only},
    state::{AppState, EngineMessage, ToastKind},
};
use crate::{startup::Handles, terminal};

pub(super) async fn execute(effects: Vec<Effect>, state: &mut AppState, handles: &mut Handles) {
    for effect in effects {
        Box::pin(execute_one(effect, state, handles)).await;
    }
}

pub(super) async fn execute_one(effect: Effect, state: &mut AppState, handles: &mut Handles) {
    match effect {
        Effect::Submit { .. }
        | Effect::Interrupt { .. }
        | Effect::OpenSession { .. }
        | Effect::NewSession
        | Effect::ForkSession { .. }
        | Effect::Rewind { .. }
        | Effect::WritePlan { .. }
        | Effect::SideRequest { .. }
        | Effect::OpenChildSession { .. }
        | Effect::ResumeChild { .. }
        | Effect::StopBackgroundCommand { .. }
        | Effect::CancelChild { .. } => {
            Box::pin(session_effects::execute(effect, state, handles)).await;
        }
        Effect::WriteConfig { .. }
        | Effect::WriteConfigMany { .. }
        | Effect::WriteSetting { .. }
        | Effect::WriteSettingMany { .. }
        | Effect::ResetSettingMany { .. }
        | Effect::ResetConfig { .. }
        | Effect::ResetConfigMany { .. }
        | Effect::SetModelProtocol { .. }
        | Effect::ClearModelProtocol { .. }
        | Effect::RevokeGrant(_)
        | Effect::SetModel { .. } => {
            Box::pin(config_effects::execute(effect, state, handles)).await;
        }
        Effect::ApplyExtensionConfig(_) | Effect::ReloadExtensions => {
            Box::pin(extension_effects::execute(effect, state, handles)).await;
        }
        Effect::CreateCustomProvider(_)
        | Effect::CreateStarterExtension { .. }
        | Effect::InstallExtension { .. }
        | Effect::BeginSubscription { .. } => {
            auth_ext_effects::execute(effect, handles).await;
        }
        Effect::RunSubtask { .. }
        | Effect::RunDynamicWorkflow { .. }
        | Effect::RunDeepResearch { .. } => {
            workflow_effects::execute(effect, state, handles);
        }
        Effect::EnsureTurn { session } => {
            if let Some(bridge) = handles.bridges.get(&session) {
                bridge.ensure_turn().await;
            }
        }
        other => execute_background_or_ui(other, state, handles),
    }
}

fn execute_background_or_ui(effect: Effect, state: &mut AppState, handles: &mut Handles) {
    match effect {
        Effect::StoreApiKey { provider, key } => {
            background::spawn_store_api_key(handles, provider, key);
        }
        Effect::RemoveCredential { provider, method } => {
            background::spawn_remove_credential(handles, provider, method);
        }
        Effect::RefreshProviders => background::spawn_refresh_providers(handles),
        Effect::LoadModels {
            target,
            provider_filter,
            scope,
            focus_effort,
        } => {
            background::spawn_load_models(handles, target, provider_filter, scope, focus_effort);
        }
        Effect::LoadConfigModelSlot { slot, scope } => {
            background::spawn_load_config_model_slot(handles, slot, scope);
        }
        Effect::LoadOnboardingModels { scope } => {
            background::spawn_load_onboarding_models(handles, scope);
        }
        Effect::LoadSessions => background::spawn_load_sessions(handles),
        Effect::LoadConfig(target) => background::spawn_load_config(handles, state, target),
        Effect::LoadTree { session } => background::spawn_load_tree(handles, session),
        Effect::LoadPlan { session } => background::spawn_load_plan(handles, session),
        Effect::MeasureContext { session } => {
            if let Some(session_state) = state.sessions.get(&session) {
                let model = session_state.model.clone();
                background::spawn_measure_context(handles, session, model);
            }
        }
        Effect::LoadContext { session } => background::spawn_load_context(handles, session),
        Effect::RequestCompaction {
            session,
            instructions,
        } => {
            if let Some(bridge) = handles.bridges.get(&session) {
                begin_slash_run(state, &session, bridge);
            }
            background::spawn_request_compaction(handles, session, instructions);
        }
        Effect::LoadFiles {
            request_id,
            session,
            prefix,
        } => background::spawn_load_files(handles, request_id, session, prefix),
        Effect::RefreshSkills => background::spawn_refresh_skills(handles),
        Effect::LoadSkill {
            session,
            name,
            args,
            typed,
        } => background::spawn_load_skill(handles, session, name, args, typed),
        Effect::BackgroundCommand { session } => {
            if let Some(bridge) = handles.bridges.get(&session) {
                let detached = bridge.runner().background_foreground_command()
                    || bridge.runner().background_foreground_subtask();
                if !detached {
                    state.set_toast(rust_i18n::t!("app.no_running_command"), ToastKind::Info);
                }
            }
        }
        Effect::LoadTaskOutput { session, task_id } => {
            background::spawn_load_task_output(handles, session, task_id);
        }
        Effect::Copy { text } => {
            let _ = terminal::copy_text(&text);
        }
        Effect::ExportTranscript { session, path } => {
            spawn_export_transcript(state, handles, session, path);
        }
        Effect::LoadAgents { direct_args } => {
            let agents =
                lh_core::api::agents::catalog_entries(&handles.shared_configuration().get());
            let _ = handles.engine_tx.send(EngineMessage::AgentsLoaded {
                agents,
                direct_args,
            });
        }
        Effect::LoadDynamicWorkflows { direct_args } => {
            let home = handles.home().to_path_buf();
            let workspace_root = handles.workspace_root().to_path_buf();
            let tx = handles.engine_tx.clone();
            tokio::task::spawn_blocking(move || {
                let files = lh_core::api::dynamic_workflows::discover_dynamic_workflows(
                    &home,
                    &workspace_root,
                );
                let _ = tx.send(EngineMessage::DynamicWorkflowsLoaded { files, direct_args });
            });
        }
        Effect::Quit => {
            state.running = false;
        }
        _ => {}
    }
}

pub(super) fn begin_slash_run(
    state: &mut AppState,
    session: &str,
    bridge: &crate::engine::SessionBridge,
) {
    if !bridge.is_turn_running()
        && state
            .sessions
            .get(session)
            .is_some_and(|session_state| session_state.active_slash_runs == 0)
    {
        bridge.reset_interrupt();
    }
    if let Some(session_state) = state.sessions.get_mut(session) {
        session_state.active_slash_runs += 1;
    }
}

pub(super) fn open_child_session_effect(state: &AppState, handles: &mut Handles, id: String) {
    let generation = state.child_view_generation;
    spawn_open_read_only(handles, id, None, true, generation);
}
