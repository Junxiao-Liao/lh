use std::time::Duration;

use lh_core::{EntryKind, MessageEntry, ToolCall, ToolResult, WriteScope};
use ratatui::{Terminal, backend::Backend};
use tokio::sync::mpsc;

use super::{effect::Effect, state::*, update::{Event, update}};
use crate::{
    config::{self, KeyRow},
    engine::now_ms,
    login, models, notifications, render,
    sessions,
    startup::Handles,
    terminal::Input,
    theme,
    transcript::{Block, RenderCache, ToolStatus},
};

const PAGE_SIZE: std::num::NonZeroU16 = match std::num::NonZeroU16::new(200) {
    Some(value) => value,
    None => std::num::NonZeroU16::MIN,
};

pub async fn run<B: Backend>(
    terminal: &mut Terminal<B>,
    mut state: AppState,
    mut handles: Handles,
    mut input_rx: mpsc::UnboundedReceiver<Input>,
    mut engine_rx: mpsc::UnboundedReceiver<EngineMessage>,
    resume: Option<crate::ext::ResumeTarget>,
) -> Result<(), String> {
    if let Some(target) = resume {
        apply_startup_resume(target, &mut state, &mut handles).await;
    }
    let mut cache = RenderCache::new();
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    while state.running {
        terminal
            .draw(|frame| render::draw(frame, &state, &mut cache))
            .map_err(|error| error.to_string())?;
        let event = tokio::select! {
            Some(input) = input_rx.recv() => Event::Input(input),
            Some(message) = engine_rx.recv() => Event::Engine(message),
            _ = tick.tick() => Event::Tick,
        };
        if let Event::Engine(EngineMessage::SessionOpened(opened)) = event {
            let SessionOpened { id, result, after } = *opened;
            finish_session_open(id, result, after, &mut state, &mut handles).await;
            continue;
        }
        let effects = update(&mut state, event);
        execute(effects, &mut state, &mut handles).await;
    }
    for bridge in handles.bridges.values() {
        bridge.close().await;
    }
    Ok(())
}

async fn apply_startup_resume(
    target: crate::ext::ResumeTarget,
    state: &mut AppState,
    handles: &mut Handles,
) {
    match target {
        crate::ext::ResumeTarget::Picker => {
            let listings = sessions::load(&handles.workspace_root).await;
            state.overlay = Some(Overlay::SessionPicker(sessions::SessionPicker::new(listings)));
        }
        crate::ext::ResumeTarget::Last => {
            let listings = sessions::load(&handles.workspace_root).await;
            match listings.first() {
                Some(listing) => {
                    execute_one(
                        Effect::OpenSession {
                            id: listing.id.as_str().to_owned(),
                        },
                        state,
                        handles,
                    )
                    .await;
                }
                None => {
                    state.status_message =
                        Some(rust_i18n::t!("app.no_sessions_to_resume").to_string());
                }
            }
        }
        crate::ext::ResumeTarget::Session(id) => {
            execute_one(Effect::OpenSession { id }, state, handles).await;
        }
    }
}

async fn finish_session_open(
    id: String,
    result: Result<crate::engine::SessionBridge, String>,
    after: PendingSessionAction,
    state: &mut AppState,
    handles: &mut Handles,
) {
    match result {
        Ok(bridge) => {
            handles.bridges.insert(id.clone(), bridge);
            let follow_up = match after {
                PendingSessionAction::Submit { text } => Effect::Submit { session: id, text },
                PendingSessionAction::OpenHistory => Effect::OpenSession { id },
                PendingSessionAction::LoadMemoryPresence => {
                    Effect::LoadMemoryPresence { session: id }
                }
                PendingSessionAction::SideRequest { question, cancel } => Effect::SideRequest {
                    session: id,
                    question,
                    cancel,
                },
                PendingSessionAction::RunSubtask {
                    backend,
                    agent,
                    task,
                } => Effect::RunSubtask {
                    session: id,
                    backend,
                    agent,
                    task,
                },
                PendingSessionAction::RunWorkflow {
                    name,
                    path,
                    origin,
                    arguments,
                } => Effect::RunWorkflow {
                    session: id,
                    name,
                    path,
                    origin,
                    arguments,
                },
                PendingSessionAction::RunResearch { launch } => Effect::RunResearch {
                    session: id,
                    launch,
                },
                PendingSessionAction::Reloaded => return,
            };
            Box::pin(execute_one(follow_up, state, handles)).await;
        }
        Err(error) => match after {
            PendingSessionAction::OpenHistory => match open_read_only(handles, &id).await {
                Ok((blocks, model)) => {
                    let _ = handles.engine_tx.send(EngineMessage::ReadOnlyLoaded {
                        session: id,
                        blocks,
                        model,
                    });
                }
                Err(_) => state.status_message = Some(error),
            },
            PendingSessionAction::LoadMemoryPresence => {
                state.status_message = Some(error);
                state.study = crate::modes::StudyPhase::Idle;
            }
            PendingSessionAction::SideRequest { .. } => {
                let _ = handles.engine_tx.send(EngineMessage::BtwFinished {
                    session: id,
                    result: Err(error),
                });
            }
            PendingSessionAction::Submit { .. }
            | PendingSessionAction::RunSubtask { .. }
            | PendingSessionAction::RunWorkflow { .. }
            | PendingSessionAction::RunResearch { .. }
            | PendingSessionAction::Reloaded => {
                state.status_message = Some(error);
            }
        },
    }
}

fn spawn_session_open(
    id: &str,
    after: PendingSessionAction,
    handles: &Handles,
) -> Result<(), String> {
    let pending = handles.prepare_open_session(id)?;
    let open_id = id.to_owned();
    tokio::spawn(async move {
        let result = crate::engine::SessionBridge::open(
            &pending.workspace_root,
            pending.project,
            &pending.session_id,
            pending.capabilities,
            pending.engine_tx.clone(),
        )
        .await;
        let _ = pending.engine_tx.send(EngineMessage::SessionOpened(Box::new(
            SessionOpened {
                id: open_id,
                result,
                after,
            },
        )));
    });
    Ok(())
}

async fn execute(effects: Vec<Effect>, state: &mut AppState, handles: &mut Handles) {
    for effect in effects {
        execute_one(effect, state, handles).await;
    }
}

async fn execute_one(effect: Effect, state: &mut AppState, handles: &mut Handles) {
    match effect {
        Effect::Submit { session, text } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) =
                    spawn_session_open(&session, PendingSessionAction::Submit { text }, handles)
                {
                    state.status_message = Some(error);
                }
                return;
            }
            if let Some(bridge) = handles.bridges.get(&session) {
                if let Some(session_state) = state.sessions.get_mut(&session) {
                    session_state.turn_started_ms = Some(now_ms().0);
                }
                if let Err(error) = bridge.submit(&text).await {
                    state.status_message = Some(error);
                }
            }
        }
        Effect::Interrupt { session } => {
            if let Some(bridge) = handles.bridges.get(&session) {
                bridge.interrupt();
            }
        }
        Effect::OpenSession { id } => {
            if !handles.bridges.contains_key(&id) {
                if let Err(error) =
                    spawn_session_open(&id, PendingSessionAction::OpenHistory, handles)
                {
                    match open_read_only(handles, &id).await {
                        Ok((blocks, model)) => {
                            let _ = handles.engine_tx.send(EngineMessage::ReadOnlyLoaded {
                                session: id,
                                blocks,
                                model,
                            });
                        }
                        Err(_) => state.status_message = Some(error),
                    }
                }
                return;
            }
            let blocks = load_history(handles, &id).await;
            let model = handles.default_model.clone().unwrap_or_else(|| "no model".to_owned());
            let session_state = state
                .sessions
                .entry(id.clone())
                .or_insert_with(|| SessionState::new(&id, &model));
            session_state.transcript = crate::transcript::Transcript::new(crate::transcript::DEFAULT_BLOCK_LIMIT);
            for block in blocks {
                session_state.transcript.push(block);
            }
            if let Some(bridge) = handles.bridges.get(&id) {
                let plan = bridge.runner().plan().await.unwrap_or_default();
                if !plan.is_empty() {
                    session_state.transcript.push(Block::Plan { entries: plan });
                }
                if let Ok(totals) = bridge.runner().usage_totals().await {
                    session_state.generation = GenerationStats::from_totals(totals);
                }
                session_state.tasks = bridge.runner().background_tasks().await.unwrap_or_default();
                session_state.children = bridge.runner().children().await;
            }
            state.tabs.open(&id, "");
            state.overlay = None;
        }
        Effect::NewSession => {
            let id = format!("s-{}", now_ms().0);
            let model = handles.default_model.clone().unwrap_or_else(|| "no model".to_owned());
            state.sessions.insert(id.clone(), SessionState::new(&id, &model));
            state.tabs.open(&id, "");
            state.overlay = None;
        }
        Effect::CloseSession { id } => {
            if let Some(bridge) = handles.bridges.remove(&id) {
                bridge.close().await;
            }
            state.sessions.remove(&id);
            if let Some(index) = state.tabs.entries().iter().position(|entry| entry.id == id) {
                state.tabs.close(index);
            }
            if state.tabs.is_empty() {
                state.running = false;
            }
        }
        Effect::WriteConfig { key, value, scope } => {
            let result = write_config_key(
                &mut handles.writer,
                &handles.workspace_root,
                &key,
                &value,
                scope,
                now_ms(),
            )
            .await;
            refresh_config_state(state, handles);
            let _ = handles.engine_tx.send(EngineMessage::ConfigWritten(result));
        }
        Effect::WriteSetting { key, value, scope } => {
            if let Err(error) = handles.writer.set(&key, &value, scope, now_ms()).await {
                state.status_message = Some(error.to_string());
            }
            refresh_config_state(state, handles);
        }
        Effect::DismissAutoStudy => {
            match handles
                .auto_study
                .record(lh_core::AutoStudy::Never, now_ms())
                .await
            {
                Ok(()) => state.auto_study = lh_core::AutoStudy::Never,
                Err(error) => state.status_message = Some(error.to_string()),
            }
        }
        Effect::LoadMemoryPresence { session } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::LoadMemoryPresence,
                    handles,
                ) {
                    state.status_message = Some(error);
                    state.study = crate::modes::StudyPhase::Idle;
                }
                return;
            }
            let present = match handles.bridges.get(&session) {
                Some(bridge) => bridge.runner().has_memory_entries().await,
                None => false,
            };
            let _ = handles.engine_tx.send(EngineMessage::MemoryPresence { session, present });
        }
        Effect::ResetConfig { key, scope } => {
            let result = handles
                .writer
                .reset(&key, scope)
                .await
                .map(|_| rust_i18n::t!("config.saved", key = key.as_str(), scope = scope.as_str()).to_string())
                .map_err(|error| error.to_string());
            refresh_config_state(state, handles);
            let _ = handles.engine_tx.send(EngineMessage::ConfigWritten(result));
        }
        Effect::RevokeGrant(entry) => {
            let session_grants = active_session_grants(handles, state);
            let result = config::revoke_grant(
                &handles.project_grants,
                &handles.project_trust,
                session_grants.as_ref(),
                &entry,
            )
            .await;
            let _ = handles.engine_tx.send(EngineMessage::GrantRevoked(result));
        }
        Effect::StoreApiKey { provider, key } => {
            let result = login::store_api_key(&handles.credentials, &provider, &key, now_ms()).await;
            let _ = handles.engine_tx.send(EngineMessage::CredentialDone { provider, result });
        }
        Effect::RemoveCredential { provider, method } => {
            let result = login::remove(&handles.credentials, &provider, &method).await;
            let _ = handles.engine_tx.send(EngineMessage::CredentialDone { provider, result });
        }
        Effect::BeginSubscription { provider, method } => {
            let saved = login::saved_tokens(&handles.credentials, &provider, &method).await;
            match login::begin_subscription(&handles.login, saved.as_ref()).await {
                Ok(attempt) => {
                    let url = attempt.authorize_url.clone();
                    let _ = handles.engine_tx.send(EngineMessage::SubscriptionUrl { provider: provider.clone(), url: Ok(url) });
                    let login_handle = handles.login.clone();
                    let engine_tx = handles.engine_tx.clone();
                    tokio::spawn(async move {
                        let result = login::complete_subscription(&login_handle, attempt, &provider, now_ms()).await;
                        let _ = engine_tx.send(EngineMessage::SubscriptionDone { provider, result });
                    });
                }
                Err(error) => {
                    let _ = handles.engine_tx.send(EngineMessage::SubscriptionUrl { provider, url: Err(error) });
                }
            }
        }
        Effect::SetModel { session, reference } => {
            let result = match handles.bridges.get(&session) {
                Some(bridge) => bridge.runner().set_model(&reference, now_ms()).await.map_err(|error| error.to_string()),
                None => Ok(()),
            };
            if result.is_ok() {
                handles.default_model = Some(reference.clone());
                state.current_provider = reference.split('/').next().unwrap_or("").to_owned();
                if let Some(session_state) = state.sessions.get_mut(&session) {
                    session_state.model = reference.clone();
                }
            }
            let _ = handles.engine_tx.send(EngineMessage::ModelSet(result));
        }
        Effect::LoadModels { provider } => {
            let models = match handles.providers.get(&provider) {
                Some(declaration) => {
                    models::load_models(&handles.catalog, declaration, &handles.credentials, now_ms()).await
                }
                None => Err(format!("unknown provider {provider}")),
            };
            let _ = handles.engine_tx.send(EngineMessage::ModelsLoaded { provider, models });
        }
        Effect::LoadSessions => {
            let listings = sessions::load(&handles.workspace_root).await;
            let _ = handles.engine_tx.send(EngineMessage::SessionsLoaded(listings));
        }
        Effect::LoadConfig => {
            let keys = config_keys(handles);
            let grants = match active_session_grants(handles, state) {
                Some(session_grants) => {
                    config::load_grants(
                        &handles.project_grants,
                        &handles.project_trust,
                        &session_grants,
                    )
                    .await
                }
                None => {
                    config::load_project_grants(&handles.project_grants, &handles.project_trust)
                        .await
                }
            };
            #[cfg(feature = "bundled")]
            let sandbox_range = match state.tabs.active_id().and_then(|id| handles.bridges.get(id)) {
                Some(bridge) => Some(bridge.runner().sandbox_range().await.full_lines()),
                None => None,
            };
            #[cfg(not(feature = "bundled"))]
            let sandbox_range = None;
            let _ = handles.engine_tx.send(EngineMessage::ConfigLoaded { keys, grants, sandbox_range });
        }
        Effect::LoadTree { session } => {
            let entries = load_tree(handles, &session).await;
            let _ = handles.engine_tx.send(EngineMessage::TreeLoaded { session, entries });
        }
        Effect::Rewind { session, ordinal } => {
            let result = match handles.bridges.get(&session) {
                Some(bridge) => bridge.runner().set_active_leaf(Some(ordinal), now_ms()).await.map_err(|error| error.to_string()),
                None => Err("no active session".to_owned()),
            };
            let _ = handles.engine_tx.send(EngineMessage::Rewound(result));
        }
        Effect::LoadPlan { session } => {
            let entries = match handles.bridges.get(&session) {
                Some(bridge) => bridge.runner().plan().await.unwrap_or_default(),
                None => Vec::new(),
            };
            let _ = handles.engine_tx.send(EngineMessage::PlanLoaded { session, entries });
        }
        Effect::WritePlan { session, entries } => {
            let result = match handles.bridges.get(&session) {
                Some(bridge) => bridge.runner().set_plan(entries, now_ms()).await.map_err(|error| error.to_string()),
                None => Err("no active session".to_owned()),
            };
            let _ = handles.engine_tx.send(EngineMessage::PlanWritten(result));
        }
        Effect::SideRequest { session, question, cancel } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::SideRequest { question, cancel },
                    handles,
                ) {
                    let _ = handles
                        .engine_tx
                        .send(EngineMessage::BtwFinished { session, result: Err(error) });
                }
                return;
            }
            let Some(bridge) = handles.bridges.get(&session) else {
                return;
            };
            let runner = std::sync::Arc::clone(bridge.runner());
            let engine_tx = handles.engine_tx.clone();
            let (delta_tx, mut delta_rx) = mpsc::unbounded_channel::<lh_core::ModelStreamEvent>();
            let forward_session = session.clone();
            let forward_tx = engine_tx.clone();
            tokio::spawn(async move {
                while let Some(event) = delta_rx.recv().await {
                    if let lh_core::ModelStreamEvent::TextDelta(text) = event {
                        let _ = forward_tx.send(EngineMessage::BtwDelta { session: forward_session.clone(), text });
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
            let report = match handles.bridges.get(&session) {
                Some(bridge) => bridge.runner().context_report().await.map_err(|error| error.to_string()),
                None => Err("no active session".to_owned()),
            };
            let _ = handles.engine_tx.send(EngineMessage::ContextLoaded { session, report });
        }
        Effect::RequestCompaction { session, instructions } => {
            let result = match handles.bridges.get(&session) {
                Some(bridge) => {
                    let mut clock = now_ms;
                    bridge.runner().request_compaction(instructions, &mut clock).await.map_err(|error| error.to_string())
                }
                None => Err("no active session".to_owned()),
            };
            let _ = handles.engine_tx.send(EngineMessage::CompactionRequested { session, result });
        }
        Effect::LoadFiles { prefix } => {
            let files = crate::composer::complete_files(&handles.workspace_root, &prefix, 50);
            let _ = handles.engine_tx.send(EngineMessage::FilesLoaded(files));
        }
        Effect::BackgroundCommand { session } => {
            if let Some(bridge) = handles.bridges.get(&session) {
                let detached = bridge.runner().background_foreground_command()
                    || bridge.runner().background_foreground_subtask();
                if !detached {
                    state.status_message = Some(rust_i18n::t!("app.no_running_command").to_string());
                }
            }
        }
        Effect::LoadTaskOutput { session, task_id } => {
            let output = match handles.bridges.get(&session) {
                Some(bridge) => bridge
                    .runner()
                    .task_output(&task_id, 0)
                    .await
                    .map(|query| query.output)
                    .map_err(|error| error.to_string()),
                None => Err("no active session".to_owned()),
            };
            let _ = handles.engine_tx.send(EngineMessage::TaskOutputLoaded {
                session,
                task_id: task_id.as_str().to_owned(),
                output,
            });
        }
        Effect::EnsureTurn { session } => {
            if let Some(bridge) = handles.bridges.get(&session) {
                bridge.ensure_turn().await;
            }
        }
        Effect::Notify { message } => {
            let _ = notifications::emit(&message);
        }
        Effect::Copy { text } => {
            let _ = copy_osc52(&text);
        }
        Effect::LoadAgents => {
            let agents = lh_core::all_catalog_entries(&handles.shared_configuration.get());
            let _ = handles.engine_tx.send(EngineMessage::AgentsLoaded(agents));
        }
        Effect::LoadWorkflows => {
            let files = lh_core::discover_workflows(&handles.home, &handles.workspace_root);
            let _ = handles.engine_tx.send(EngineMessage::WorkflowsLoaded(files));
        }
        Effect::RunSubtask { session, backend, agent, task } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::RunSubtask {
                        backend,
                        agent,
                        task,
                    },
                    handles,
                ) {
                    state.status_message = Some(error);
                }
                return;
            }
            let Some(bridge) = handles.bridges.get(&session) else {
                return;
            };
            let runner = std::sync::Arc::clone(bridge.runner());
            let tx = handles.engine_tx.clone();
            tokio::spawn(async move {
                let result = runner
                    .request_subtask(
                        lh_core::SubtaskRequest {
                            backend: Some(backend),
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
        Effect::RunWorkflow { session, name, path, origin, arguments } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::RunWorkflow {
                        name,
                        path,
                        origin,
                        arguments,
                    },
                    handles,
                ) {
                    state.status_message = Some(error);
                }
                return;
            }
            let Some(bridge) = handles.bridges.get(&session) else {
                return;
            };
            let runner = std::sync::Arc::clone(bridge.runner());
            let tx = handles.engine_tx.clone();
            let file = lh_core::WorkflowFile { name: name.clone(), path, origin };
            let source = match lh_core::read_workflow_source(&file) {
                Ok(source) => source,
                Err(error) => {
                    let _ = tx.send(EngineMessage::WorkflowFinished {
                        session,
                        result: Err(error.to_string()),
                    });
                    return;
                }
            };
            let trust_store = handles.project_trust.clone();
            let (arguments, budget_tokens) = parse_workflow_arguments(&arguments);
            state.status_message = Some(rust_i18n::t!("app.workflow_progress", name = name.as_str(), phase = "").to_string());
            tokio::spawn(async move {
                if origin == lh_core::WorkflowOrigin::Project {
                    let decider = crate::engine::InteractiveTrustDecider { engine_tx: tx.clone() };
                    match lh_core::ensure_workflow_trusted(&trust_store, &decider, &name, &source, now_ms()).await {
                        Ok(true) => {}
                        Ok(false) => {
                            let _ = tx.send(EngineMessage::WorkflowFinished {
                                session,
                                result: Err(rust_i18n::t!("app.workflow_trust_refused", name = name.as_str()).to_string()),
                            });
                            return;
                        }
                        Err(error) => {
                            let _ = tx.send(EngineMessage::WorkflowFinished {
                                session,
                                result: Err(error.to_string()),
                            });
                            return;
                        }
                    }
                }
                let result = runner
                    .run_workflow(&name, origin, &source, arguments, budget_tokens, None, now_ms())
                    .await
                    .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::WorkflowFinished { session, result });
            });
        }
        Effect::RunResearch { session, launch } => {
            if !handles.bridges.contains_key(&session) {
                if let Err(error) = spawn_session_open(
                    &session,
                    PendingSessionAction::RunResearch { launch },
                    handles,
                ) {
                    state.status_message = Some(error);
                }
                return;
            }
            let Some(bridge) = handles.bridges.get(&session) else {
                return;
            };
            let runner = std::sync::Arc::clone(bridge.runner());
            let tx = handles.engine_tx.clone();
            tokio::spawn(async move {
                let result = runner
                    .run_research(*launch, now_ms())
                    .await
                    .map(Box::new)
                    .map_err(|error| error.to_string());
                let _ = tx.send(EngineMessage::ResearchFinished { session, result });
            });
        }
        Effect::OpenChildSession { id } => {
            match open_read_only(handles, &id).await {
                Ok((blocks, model)) => {
                    let _ = handles.engine_tx.send(EngineMessage::ReadOnlyLoaded {
                        session: id,
                        blocks,
                        model,
                    });
                }
                Err(error) => state.status_message = Some(error),
            }
        }
        Effect::ReloadExtensions => {
            let active_id = state
                .tabs
                .active_id()
                .filter(|id| {
                    state
                        .sessions
                        .get(*id)
                        .is_some_and(|session| !session.read_only)
                })
                .map(str::to_owned);
            let had_active_bridge = active_id
                .as_deref()
                .is_some_and(|id| handles.bridges.contains_key(id));
            match handles.reload_extensions().await {
                Ok(report) => {
                    state.providers = report.provider_choices;
                    if let Some(session) = state.active_session_mut() {
                        for error in report.errors {
                            session.transcript.push(Block::System { text: error });
                        }
                    }
                    state.status_message = Some(
                        rust_i18n::t!("app.reloaded", extensions = report.extension_count, providers = report.provider_count)
                            .to_string(),
                    );
                    if had_active_bridge
                        && let Some(id) = active_id
                        && let Err(error) =
                            spawn_session_open(&id, PendingSessionAction::Reloaded, handles)
                    {
                        state.status_message = Some(error);
                    }
                }
                Err(error) => {
                    state.status_message = Some(
                        rust_i18n::t!("app.reload_failed", detail = error.as_str()).to_string(),
                    );
                }
            }
        }
        Effect::Quit => {
            state.running = false;
        }
    }
}

fn parse_workflow_arguments(text: &str) -> (serde_json::Value, Option<u64>) {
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
            value.as_object_mut().map(|object| object.remove("budget_tokens"));
        }
        return (value, budget);
    }
    (serde_json::json!({ "text": trimmed }), None)
}

async fn open_read_only(handles: &Handles, id: &str) -> Result<(Vec<Block>, String), String> {
    let session_id = lh_core::SessionId::new(id).map_err(|error| error.to_string())?;
    let sessions = handles.workspace_root.join(".agents").join("sessions");
    let view = lh_core::bootstrap::open_read_only_session(&sessions, &session_id)
        .await
        .map_err(|error| error.to_string())?;
    let metadata = view.metadata().await.map_err(|error| error.to_string())?;
    let mut entries = Vec::new();
    let mut after = None;
    loop {
        let page = view
            .history_page(after, PAGE_SIZE)
            .await
            .map_err(|error| error.to_string())?;
        if page.is_empty() {
            break;
        }
        after = Some(page[page.len() - 1].ordinal);
        entries.extend(page);
    }
    let model = metadata
        .model
        .unwrap_or_else(|| handles.default_model.clone().unwrap_or_else(|| "no model".to_owned()));
    Ok((entries_to_blocks(&entries), model))
}

pub async fn write_config_key(
    writer: &mut lh_core::ConfigurationWriter,
    workspace_root: &std::path::Path,
    key: &str,
    value: &str,
    scope: WriteScope,
    now: lh_core::TimestampMs,
) -> Result<String, String> {
    if key == "theme" {
        theme::load_theme(workspace_root, value)?;
    }
    writer
        .set(key, value, scope, now)
        .await
        .map(|_| {
            rust_i18n::t!("config.saved", key = key, scope = scope.as_str()).to_string()
        })
        .map_err(|error| error.to_string())
}

pub fn refresh_theme_from_config(
    state: &mut AppState,
    workspace_root: &std::path::Path,
    configuration: &lh_core::Configuration,
) {
    let configured = theme::ThemeKey::resolve(configuration);
    let (new_theme, diagnostic) = theme::active_theme(workspace_root, &configured);
    state.theme = new_theme;
    if let Some(message) = diagnostic {
        state.status_message = Some(message);
    }
}

fn refresh_config_state(state: &mut AppState, handles: &mut Handles) {
    let configuration = handles.writer.configuration();
    handles
        .shared_configuration
        .replace(configuration.clone());
    let now = now_ms();
    for bridge in handles.bridges.values() {
        bridge.runner().observe_mode(now);
    }
    state.mode = lh_core::ApprovalModeKey::resolve(configuration)
        .resolved_for_variant(cfg!(feature = "bundled"))
        .as_str()
        .to_owned();
    state.reviewer_model_configured =
        lh_core::ReviewerModelKey::resolve(configuration).is_some();
    refresh_theme_from_config(state, &handles.workspace_root, configuration);
    state.notifications_enabled = crate::notifications::NotificationsEnabledKey::resolve(configuration);
    state.keymap = crate::keymap::Keymap::defaults()
        .with_overrides(&crate::keymap::KeymapOverridesKey::resolve(configuration));
    if let Some(reference) = lh_core::ModelKey::resolve(configuration) {
        handles.default_model = Some(reference.as_str().to_owned());
    }
    let thinking = lh_core::ThinkingKey::resolve(configuration).as_f64();
    handles.thinking = thinking;
    state.thinking = thinking;
}

fn config_keys(handles: &Handles) -> Vec<KeyRow> {
    let configuration = handles.writer.configuration();
    let names = [
        "approval.mode",
        "approval.reviewer.model",
        "approval.reviewer.effort",
        "model",
        "thinking",
        "theme",
        "notifications.enabled",
        "keymap.overrides",
        "subagents.backend",
        "subagents.default_model",
        "subagents.models.explore",
        "subagents.models.general",
        "subagents.general.enabled",
        "subagents.max_concurrent",
        "workflows.backend",
        "workflows.default_model",
        "research.search_tools",
        "research.fetch_tools",
        "research.default_depth",
        "research.parallel",
        "research.model",
        "debug_log.max_bytes",
        "debug_log.max_files",
    ];
    let mut rows: Vec<KeyRow> = names
        .iter()
        .map(|name| KeyRow {
            name: name.to_string(),
            value: configuration.resolved_text(name).unwrap_or("").to_owned(),
            source: configuration.source(name),
            options: (*name == "theme")
                .then(|| theme::available_themes(&handles.workspace_root)),
        })
        .collect();
    for (name, value, source) in configuration.resolved_under(lh_core::EXTERNAL_PREFIX) {
        rows.push(KeyRow {
            name: name.to_owned(),
            value: value.to_owned(),
            source,
            options: None,
        });
    }
    rows.push(KeyRow {
        name: crate::config::ADD_KEY_ROW.to_owned(),
        value: String::new(),
        source: None,
        options: None,
    });
    rows
}

fn active_session_grants(handles: &Handles, state: &AppState) -> Option<lh_core::SessionGrants> {
    let id = state.tabs.active_id()?;
    handles.bridges.get(id).map(|bridge| bridge.runner().session_grants())
}

async fn load_history(handles: &Handles, id: &str) -> Vec<Block> {
    let Some(bridge) = handles.bridges.get(id) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    let mut after = None;
    loop {
        let Ok(page) = bridge.runner().history_page(after, PAGE_SIZE).await else {
            break;
        };
        if page.is_empty() {
            break;
        }
        after = Some(page[page.len() - 1].ordinal);
        entries.extend(page);
    }
    entries_to_blocks(&entries)
}

async fn load_tree(handles: &Handles, id: &str) -> Vec<TreeEntry> {
    let Some(bridge) = handles.bridges.get(id) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    let mut after = None;
    loop {
        let Ok(page) = bridge.runner().history_page(after, PAGE_SIZE).await else {
            break;
        };
        if page.is_empty() {
            break;
        }
        after = Some(page[page.len() - 1].ordinal);
        entries.extend(page);
    }
    entries
        .iter()
        .filter_map(|entry| match entry.kind {
            EntryKind::UserMessage | EntryKind::AssistantMessage => {
                let text = serde_json::from_str::<String>(&entry.payload).unwrap_or_default();
                let label: String = text.chars().take(60).collect();
                Some(TreeEntry { ordinal: entry.ordinal, label })
            }
            _ => None,
        })
        .collect()
}

fn entries_to_blocks(entries: &[MessageEntry]) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for entry in entries {
        match entry.kind {
            EntryKind::UserMessage => {
                if let Ok(text) = serde_json::from_str::<String>(&entry.payload) {
                    if lh_core::is_task_notification(&text) {
                        blocks.push(Block::System { text });
                    } else {
                        blocks.push(Block::User { text });
                    }
                }
            }
            EntryKind::AssistantMessage => {
                if let Ok(text) = serde_json::from_str::<String>(&entry.payload) {
                    blocks.push(Block::Assistant { text });
                }
            }
            EntryKind::ToolCall => {
                if let Ok(call) = serde_json::from_str::<ToolCall>(&entry.payload) {
                    blocks.push(Block::Tool {
                        call_id: call.call_id,
                        tool_name: call.tool_name,
                        operation: call.arguments,
                        status: ToolStatus::Unknown,
                        duration_ms: 0,
                        output: None,
                        output_file: None,
                        live_tail: None,
                        expanded: false,
                    });
                }
            }
            EntryKind::ToolResult => {
                if let Ok(result) = serde_json::from_str::<ToolResult>(&entry.payload)
                    && let Some(Block::Tool { status, output, output_file, .. }) = blocks
                        .iter_mut()
                        .rev()
                        .find(|block| block.tool_call_id() == Some(result.call_id.as_str()))
                    {
                        *status = reload_status(&result);
                        let text = result.bounded_output.clone();
                        *output = text.map(|text| append_child_facts(text, &result));
                        *output_file = result.output_file.map(|file| file.path);
                    }
            }
            EntryKind::SubtaskReport => {
                if let Ok(report) = lh_core::payload_subtask_report(&entry.payload) {
                    blocks.push(Block::System { text: lh_core::render_subtask_report(&report) });
                }
            }
            _ => {}
        }
    }
    blocks
}

fn append_child_facts(text: String, result: &ToolResult) -> String {
    match &result.child {
        Some(child) => format!(
            "{text}\n[subagent {} {}: child {}]",
            child.agent,
            child.status.as_str(),
            child.child_id.as_str()
        ),
        None => text,
    }
}

fn reload_status(result: &ToolResult) -> ToolStatus {
    use lh_core::{ExecutionOutcome, Termination};
    if matches!(result.termination, Some(Termination::Interrupted)) {
        return ToolStatus::Interrupted;
    }
    match result.execution_outcome {
        ExecutionOutcome::Completed => ToolStatus::Completed,
        ExecutionOutcome::Running => ToolStatus::Background,
        ExecutionOutcome::Failed => ToolStatus::Failed,
        ExecutionOutcome::Rejected => ToolStatus::Rejected,
        ExecutionOutcome::Unknown => ToolStatus::Unknown,
    }
}

fn copy_osc52(text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let encoded = base64_encode(text.as_bytes());
    let mut stdout = std::io::stdout();
    write!(stdout, "\x1b]52;c;{encoded}\x1b\\")?;
    stdout.flush()
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        result.push(TABLE[(triple >> 18) as usize & 63] as char);
        result.push(TABLE[(triple >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            result.push(TABLE[(triple >> 6) as usize & 63] as char);
        } else {
            result.push('=');
        }
        if chunk.len() > 2 {
            result.push(TABLE[triple as usize & 63] as char);
        } else {
            result.push('=');
        }
    }
    result
}