use rust_i18n::t;
use tokio::sync::mpsc;

use super::{
    background,
    config_sync::{refresh_config_state, write_config_key},
    effect::Effect,
    event::RewoundTranscript,
    session_open::{
        open_loaded_session, spawn_export_transcript, spawn_open_read_only, spawn_session_open,
    },
    state::{AppState, EngineMessage, PendingSessionAction, SessionState, ToastKind},
};
use crate::{config, engine::now_ms, login, startup::Handles, terminal};

pub async fn execute(effects: Vec<Effect>, state: &mut AppState, handles: &mut Handles) {
    for effect in effects {
        execute_one(effect, state, handles).await;
    }
}

pub async fn execute_one(effect: Effect, state: &mut AppState, handles: &mut Handles) {
    match effect {
        Effect::Submit { session, text } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::Submit { text: text.clone() },
                    handles,
                ) {
                    let _ = handles.engine_tx.send(EngineMessage::SubmitFailed {
                        session,
                        text,
                        error,
                    });
                }
                return;
            }
            if let Some(bridge) = handles.bridges.get(&session) {
                if let Some(session_state) = state.sessions.get_mut(&session) {
                    session_state.turn_started_ms = Some(now_ms().0);
                }
                if let Err(error) = bridge.submit(&text).await {
                    let _ = handles.engine_tx.send(EngineMessage::SubmitFailed {
                        session,
                        text,
                        error,
                    });
                }
            }
        }
        Effect::Interrupt { session } => {
            if let Some(bridge) = handles.bridges.get(&session) {
                bridge.interrupt();
            }
            super::overlay_prompt::prune_closed_interactions(state);
        }
        Effect::OpenSession { id } => {
            let root = state.root_session_id().to_owned();
            if root != id {
                if state.switching_busy() {
                    state.set_toast(rust_i18n::t!("app.session_switch_busy"), ToastKind::Warning);
                    return;
                }
                if let Some(bridge) = handles.bridges.remove(&root) {
                    tokio::spawn(async move {
                        bridge.close().await;
                    });
                }
                state.collapse_view_chain(&id);
            }
            if !handles.bridges.contains_key(&id) {
                if let Err(error) =
                    spawn_session_open(&id, PendingSessionAction::OpenHistory, handles)
                {
                    spawn_open_read_only(handles, id, Some(error), false, 0);
                }
                return;
            }
            open_loaded_session(id, state, handles).await;
        }
        Effect::NewSession => {
            if state.switching_busy() {
                state.set_toast(rust_i18n::t!("app.session_switch_busy"), ToastKind::Warning);
                return;
            }
            let root = state.root_session_id().to_owned();
            if let Some(bridge) = handles.bridges.remove(&root) {
                tokio::spawn(async move {
                    bridge.close().await;
                });
            }
            state.collapse_view_chain("");
            let id = format!("s-{}", now_ms().0);
            let model = handles
                .default_model
                .clone()
                .unwrap_or_else(|| rust_i18n::t!("app.no_model").to_string());
            state
                .sessions
                .insert(id.clone(), SessionState::new(&id, &model));
            state.active_id = id;
            state.clear_overlays();
        }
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
                .map(|_| {
                    rust_i18n::t!("config.saved", key = key.as_str(), scope = scope.as_str())
                        .to_string()
                })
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
        } => {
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
        Effect::ClearModelProtocol { model_ref, scope } => {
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
        Effect::RevokeGrant(entry) => {
            let session_grants = active_session_grants(handles, state);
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
        Effect::StoreApiKey { provider, key } => {
            background::spawn_store_api_key(handles, provider, key);
        }
        Effect::RemoveCredential { provider, method } => {
            background::spawn_remove_credential(handles, provider, method);
        }
        Effect::CreateCustomProvider(spec) => {
            let home = handles.home().to_path_buf();
            let credentials = handles.credentials().clone();
            let tx = handles.engine_tx.clone();
            let provider = spec.id.clone();
            tokio::spawn(async move {
                let result = match login::plan_custom_provider(&home, &spec) {
                    Ok(plan) => match login::write_custom_provider(&plan) {
                        Ok(saved_dir) => {
                            let saved_path = saved_dir.display().to_string();
                            let cred_result = match &plan.api_key {
                                Some(key) => {
                                    login::store_api_key(&credentials, &plan.id, key, now_ms())
                                        .await
                                }
                                None => Ok(()),
                            };
                            (saved_path, cred_result)
                        }
                        Err(error) => (String::new(), Err(error)),
                    },
                    Err(error) => (String::new(), Err(error)),
                };
                let _ = tx.send(EngineMessage::CustomProviderCreated {
                    provider,
                    saved_path: result.0,
                    result: result.1,
                });
            });
        }
        Effect::CreateStarterExtension { spec, scope } => {
            let workspace_root = handles.workspace_root().to_path_buf();
            let home = handles.home().to_path_buf();
            let tx = handles.engine_tx.clone();
            let name = spec.name.clone();
            tokio::task::spawn_blocking(move || {
                let result = lh_core::bootstrap::scaffold_starter_extension(
                    &workspace_root,
                    &home,
                    scope,
                    &spec,
                )
                .map(|plan| plan.directory.display().to_string())
                .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::StarterExtensionCreated { name, result });
            });
        }
        Effect::InstallExtension { source, scope } => {
            let workspace_root = handles.workspace_root().to_path_buf();
            let current_dir = handles.current_dir.clone();
            let home = handles.home().to_path_buf();
            let user = handles.user().clone();
            let project = handles.project().clone();
            let tx = handles.engine_tx.clone();
            let name = source.clone();
            tokio::spawn(async move {
                let result = lh_core::bootstrap::install_extension(
                    lh_core::bootstrap::InstallExtensionRequest {
                        workspace_root: &workspace_root,
                        home: &home,
                        cwd: &current_dir,
                        scope,
                        raw_source: &source,
                        user: &user,
                        project: &project,
                        now: now_ms(),
                    },
                )
                .await
                .map(|record| format!("{} at {}", record.extension_name, record.source_spec))
                .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::ExtensionInstalled { name, result });
            });
        }
        Effect::RefreshProviders => {
            background::spawn_refresh_providers(handles);
        }
        Effect::BeginSubscription { provider, method } => {
            let credentials = handles.credentials().clone();
            let login_handle = handles.login().clone();
            let engine_tx = handles.engine_tx.clone();
            tokio::spawn(async move {
                let saved = login::saved_tokens(&credentials, &provider, &method).await;
                match login::begin_subscription(&login_handle, saved.as_ref()).await {
                    Ok(attempt) => {
                        let url = attempt.authorize_url.clone();
                        let _ = engine_tx.send(EngineMessage::SubscriptionUrl {
                            provider: provider.clone(),
                            url: Ok(url),
                        });
                        let result = login::complete_subscription(
                            &login_handle,
                            attempt,
                            &provider,
                            now_ms(),
                        )
                        .await;
                        let _ =
                            engine_tx.send(EngineMessage::SubscriptionDone { provider, result });
                    }
                    Err(error) => {
                        let _ = engine_tx.send(EngineMessage::SubscriptionUrl {
                            provider,
                            url: Err(error),
                        });
                    }
                }
            });
        }
        Effect::SetModel {
            session,
            reference,
            scope,
        } => {
            let previous_provider = handles
                .default_model
                .as_deref()
                .and_then(|m| m.split('/').next())
                .unwrap_or("")
                .to_owned();
            let next_provider = reference.split('/').next().unwrap_or("").to_owned();
            let provider_changed =
                !previous_provider.is_empty() && previous_provider != next_provider;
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
                    let window =
                        crate::startup::lookup_cached_window(&catalog_store, &target_ref).await;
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
        Effect::LoadSessions => {
            background::spawn_load_sessions(handles);
        }
        Effect::LoadConfig(target) => {
            background::spawn_load_config(handles, state, target);
        }
        Effect::LoadTree { session } => {
            background::spawn_load_tree(handles, session);
        }
        Effect::ForkSession { session } => {
            let workspace_root = handles.workspace_root().to_path_buf();
            let copied =
                lh_core::api::storage::SessionId::new(session.clone()).map_err(|error| error.to_string());
            let result = match copied {
                Ok(id) => lh_core::bootstrap::fork_session(&workspace_root, &id, now_ms())
                    .await
                    .map_err(|error| error.to_string()),
                Err(error) => Err(error),
            };
            match result {
                Ok(id) => {
                    let id = id.as_str().to_owned();
                    state.set_toast(
                        rust_i18n::t!("app.session_copied", id = id.as_str()),
                        ToastKind::Success,
                    );
                    Box::pin(execute_one(Effect::OpenSession { id }, state, handles)).await;
                }
                Err(error) => state.set_toast(error, ToastKind::Error),
            }
        }
        Effect::Rewind {
            session,
            ordinal,
            prefill,
        } => {
            let runner = handles
                .bridges
                .get(&session)
                .map(|bridge| std::sync::Arc::clone(bridge.runner()));
            let tx = handles.engine_tx.clone();
            tokio::spawn(async move {
                let result = match runner {
                    Some(runner) => match runner.set_active_leaf(ordinal, now_ms()).await {
                        Ok(()) => {
                            let (branch, plan) = tokio::join!(
                                background::load_active_branch(&runner),
                                runner.plan(),
                            );
                            Ok(RewoundTranscript {
                                blocks: branch.blocks,
                                rewound_to_start: branch.rewound_to_start,
                                plan: plan.unwrap_or_default(),
                            })
                        }
                        Err(error) => Err(error.to_string()),
                    },
                    None => Err(t!("app.no_active_session").to_string()),
                };
                let _ = tx.send(EngineMessage::Rewound {
                    session,
                    prefill,
                    result,
                });
            });
        }
        Effect::LoadPlan { session } => {
            background::spawn_load_plan(handles, session);
        }
        Effect::WritePlan { session, entries } => {
            let runner = handles
                .bridges
                .get(&session)
                .map(|bridge| std::sync::Arc::clone(bridge.runner()));
            let tx = handles.engine_tx.clone();
            tokio::spawn(async move {
                let result = match runner {
                    Some(runner) => runner
                        .set_plan(entries, now_ms())
                        .await
                        .map_err(|error| error.to_string()),
                    None => Err(t!("app.no_active_session").to_string()),
                };
                let _ = tx.send(EngineMessage::PlanWritten(result));
            });
        }
        Effect::SideRequest {
            session,
            question,
            cancel,
        } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::SideRequest { question, cancel },
                    handles,
                ) {
                    let _ = handles.engine_tx.send(EngineMessage::BtwFinished {
                        session,
                        result: Err(error),
                    });
                }
                return;
            }
            let Some(bridge) = handles.bridges.get(&session) else {
                return;
            };
            let runner = std::sync::Arc::clone(bridge.runner());
            let engine_tx = handles.engine_tx.clone();
            let (delta_tx, mut delta_rx) = mpsc::unbounded_channel::<lh_core::api::models::ModelStreamEvent>();
            let forward_session = session.clone();
            let forward_tx = engine_tx.clone();
            tokio::spawn(async move {
                while let Some(event) = delta_rx.recv().await {
                    if let lh_core::api::models::ModelStreamEvent::TextDelta(text) = event {
                        let _ = forward_tx.send(EngineMessage::BtwDelta {
                            session: forward_session.clone(),
                            text,
                        });
                    }
                }
            });
            tokio::spawn(async move {
                let mut clock = now_ms;
                let result = runner
                    .side_request(&question, delta_tx, cancel, &mut clock)
                    .await
                    .map_err(|error| error.to_string());
                let _ = engine_tx.send(EngineMessage::BtwFinished { session, result });
            });
        }
        Effect::LoadContext { session } => {
            background::spawn_load_context(handles, session);
        }
        Effect::RequestCompaction {
            session,
            instructions,
        } => {
            background::spawn_request_compaction(handles, session, instructions);
        }
        Effect::LoadFiles {
            request_id,
            session,
            prefix,
        } => {
            background::spawn_load_files(handles, request_id, session, prefix);
        }
        Effect::RefreshSkills => {
            background::spawn_refresh_skills(handles);
        }
        Effect::LoadSkill {
            session,
            name,
            args,
            typed,
        } => {
            background::spawn_load_skill(handles, session, name, args, typed);
        }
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
        Effect::EnsureTurn { session } => {
            if let Some(bridge) = handles.bridges.get(&session) {
                bridge.ensure_turn().await;
            }
        }
        Effect::Copy { text } => {
            let _ = terminal::copy_text(&text);
        }
        Effect::ExportTranscript { session } => {
            spawn_export_transcript(state, handles, session);
        }
        Effect::LoadAgents { direct_args } => {
            let agents = lh_core::api::agents::catalog_entries(&handles.shared_configuration().get());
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
                let files = lh_core::api::dynamic_workflows::discover_dynamic_workflows(&home, &workspace_root);
                let _ = tx.send(EngineMessage::DynamicWorkflowsLoaded { files, direct_args });
            });
        }
        Effect::RunSubtask {
            session,
            agent,
            task,
        } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::RunSubtask { agent, task },
                    handles,
                ) {
                    state.set_toast(error, ToastKind::Error);
                }
                return;
            }
            let Some(bridge) = handles.bridges.get(&session) else {
                return;
            };
            begin_slash_run(state, &session, bridge);
            let runner = std::sync::Arc::clone(bridge.runner());
            let tx = handles.engine_tx.clone();
            tokio::spawn(async move {
                let result = runner
                    .request_subtask(
                        lh_core::api::session::SubtaskRequest {
                            agent,
                            task,
                            label: None,
                            model: None,
                        },
                        now_ms(),
                    )
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::SubtaskFinished { session, result });
            });
        }
        Effect::RunDynamicWorkflow {
            session,
            name,
            path,
            origin,
            arguments,
        } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::RunDynamicWorkflow {
                        name,
                        path,
                        origin,
                        arguments,
                    },
                    handles,
                ) {
                    state.set_toast(error, ToastKind::Error);
                }
                return;
            }
            let Some(bridge) = handles.bridges.get(&session) else {
                return;
            };
            begin_slash_run(state, &session, bridge);
            let runner = std::sync::Arc::clone(bridge.runner());
            let tx = handles.engine_tx.clone();
            let trust_store = handles.project_trust().clone();
            let (arguments, budget_tokens) = parse_dynamic_workflow_arguments(&arguments);
            state.set_sticky_toast(
                rust_i18n::t!(
                    "app.dynamic_workflow_progress",
                    name = name.as_str(),
                    phase = ""
                ),
                ToastKind::Info,
            );
            tokio::spawn(async move {
                let file = lh_core::api::dynamic_workflows::DynamicWorkflowFile {
                    name: name.clone(),
                    path,
                    origin,
                };
                let source = match tokio::task::spawn_blocking(move || {
                    lh_core::api::dynamic_workflows::read_dynamic_workflow_source(&file)
                })
                .await
                {
                    Ok(Ok(source)) => source,
                    Ok(Err(error)) => {
                        let _ = tx.send(EngineMessage::DynamicWorkflowFinished {
                            session,
                            result: Err(error.to_string()),
                        });
                        return;
                    }
                    Err(error) => {
                        let _ = tx.send(EngineMessage::DynamicWorkflowFinished {
                            session,
                            result: Err(error.to_string()),
                        });
                        return;
                    }
                };
                if origin == lh_core::api::dynamic_workflows::DynamicWorkflowOrigin::Project {
                    let decider = crate::engine::InteractiveTrustDecider {
                        engine_tx: tx.clone(),
                    };
                    match lh_core::api::dynamic_workflows::ensure_dynamic_workflow_trusted(
                        &trust_store,
                        &decider,
                        &name,
                        &source,
                        now_ms(),
                    )
                    .await
                    {
                        Ok(true) => {}
                        Ok(false) => {
                            let _ = tx.send(EngineMessage::DynamicWorkflowFinished {
                                session,
                                result: Err(rust_i18n::t!(
                                    "app.dynamic_workflow_trust_refused",
                                    name = name.as_str()
                                )
                                .to_string()),
                            });
                            return;
                        }
                        Err(error) => {
                            let _ = tx.send(EngineMessage::DynamicWorkflowFinished {
                                session,
                                result: Err(error.to_string()),
                            });
                            return;
                        }
                    }
                }
                let result = runner
                    .run_dynamic_workflow(
                        lh_core::api::session::DynamicWorkflowRequest {
                            name,
                            origin,
                            script: source,
                            arguments,
                            budget_tokens,
                            resume: None,
                        },
                        now_ms(),
                    )
                    .await
                    .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::DynamicWorkflowFinished { session, result });
            });
        }
        Effect::RunDeepResearch { session, launch } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::RunDeepResearch { launch },
                    handles,
                ) {
                    state.set_toast(error, ToastKind::Error);
                }
                return;
            }
            let Some(bridge) = handles.bridges.get(&session) else {
                return;
            };
            begin_slash_run(state, &session, bridge);
            let runner = std::sync::Arc::clone(bridge.runner());
            let tx = handles.engine_tx.clone();
            tokio::spawn(async move {
                let result = runner
                    .run_deep_research(*launch, now_ms())
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::DeepResearchFinished { session, result });
            });
        }
        Effect::OpenChildSession { id } => {
            let generation = state.child_view_generation;
            spawn_open_read_only(handles, id, None, true, generation);
        }
        Effect::ResumeChild { session, child_id } => {
            let Some(bridge) = handles.bridges.get(&session) else {
                state.set_toast(t!("app.no_active_session"), ToastKind::Warning);
                return;
            };
            let runner = std::sync::Arc::clone(bridge.runner());
            let tx = handles.engine_tx.clone();
            tokio::spawn(async move {
                if let Err(error) = runner.resume_child(&child_id, None, true, now_ms()).await {
                    let _ = tx.send(EngineMessage::Session {
                        session,
                        event: lh_core::api::session::SessionEvent::SystemNotice {
                            message: error.to_string(),
                        },
                    });
                }
            });
        }
        Effect::ApplyExtensionConfig(apply) => {
            let now = now_ms();
            let mut error_message: Option<String> = None;
            let has_mutations = apply.write_enabled
                || !apply.config_changes.is_empty()
                || !apply.secret_changes.is_empty();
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
            if error_message.is_none() && apply.write_enabled {
                if let Err(error) = handles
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
            if has_mutations {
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
                        refresh_config_state(state, handles);
                        if had_active_bridge
                            && active_id.is_some()
                            && let Err(error) =
                                spawn_session_open(&root_id, PendingSessionAction::Reloaded, handles)
                        {
                            state.set_toast(error, ToastKind::Error);
                        }
                    }
                    Err(error) => {
                        refresh_config_state(state, handles);
                        let _ = handles
                            .engine_tx
                            .send(EngineMessage::ConfigWritten(Err(error)));
                        return;
                    }
                }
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
        Effect::ReloadExtensions => {
            background::spawn_refresh_skills(handles);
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
                        rust_i18n::t!(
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
                        rust_i18n::t!("app.reload_failed", detail = error.as_str()),
                        ToastKind::Error,
                    );
                }
            }
        }
        Effect::Quit => {
            state.running = false;
        }
    }
}

fn begin_slash_run(state: &mut AppState, session: &str, bridge: &crate::engine::SessionBridge) {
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

fn parse_dynamic_workflow_arguments(text: &str) -> (serde_json::Value, Option<u64>) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return (serde_json::Value::Null, None);
    }
    if let Ok(mut value) = serde_json::from_str::<serde_json::Value>(trimmed)
        && value.is_object()
    {
        let budget = value
            .get("budget_tokens")
            .and_then(serde_json::Value::as_u64)
            .filter(|budget| *budget > 0);
        if budget.is_some() {
            value
                .as_object_mut()
                .map(|object| object.remove("budget_tokens"));
        }
        return (value, budget);
    }
    (serde_json::json!({ "text": trimmed }), None)
}

fn active_session_grants(handles: &Handles, state: &AppState) -> Option<lh_core::api::tools::SessionGrants> {
    handles
        .bridges
        .get(&state.active_id)
        .map(|bridge| bridge.runner().session_grants())
}
