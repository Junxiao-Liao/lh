use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use agent_client_protocol::{Agent, ConnectTo, Error, Result, Stdio};
use lh_core::{
    ApplyModelKey, ApprovalMode, ApprovalModeKey, ConfigurationKey, EditModeKey, EventSink,
    FailClosedTrust, MessageEntry, ModelKey, ModelReference, ModelRequest, ModelResponse,
    ModelReviewer, PlanEntry, ProtocolKey, Provider, ProviderError, QuestionError,
    ReviewerEffortKey, ReviewerModelKey, SessionCapabilities, SessionId, SessionListing,
    SessionRunner, ThinkingKey, ToolRegistry, TurnLoopError, WriteScope, bootstrap,
};
use tokio::sync::{Mutex, Notify, RwLock, mpsc};

use crate::{engine::now_ms, ext::ensure_auto_installed, paths};

use super::{
    commands::{SlashDisposition, try_execute_slash},
    config_options::{
        build_config_options, parse_mode_id, parse_thought_level_id, thinking_to_level_id,
    },
    domain::{ConfigOptionIr, DomainUpdate, UsageSnapshot},
    elicitation::{AcpAsker, OwnedQuestionRequest, QuestionReplySender},
    model_catalog::{
        collect_model_choices, credential_present, refresh_empty_provider_catalogs,
        refresh_stale_provider_catalogs, thinking_levels_for_model,
    },
    permissions::{AcpAnswerer, AnswerReplySender, OwnedPermissionRequest},
    projection::DomainEventSink,
    strings, v1 as acp_v1, v2 as acp_v2,
};

pub async fn run() -> i32 {
    let host = Arc::new(AcpHost::new());
    let router = Agent
        .protocol_router()
        .with_v1(acp_v1::build_agent(Arc::clone(&host)))
        .with_v2(acp_v2::build_agent(Arc::clone(&host)));
    let result = router.connect_to(Stdio::new()).await;
    host.shutdown_all().await;
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!(
                "{}",
                rust_i18n::t!(strings::RUN_ERROR, error = error.to_string())
            );
            1
        }
    }
}

pub struct AcpHost {
    state: Mutex<HostState>,
}

struct HostState {
    workspaces: HashMap<PathBuf, Arc<WorkspaceContext>>,
    sessions: HashMap<String, Arc<AcpSession>>,
    system_sections: HashMap<(PathBuf, String), Vec<String>>,
}

pub struct WorkspaceContext {
    pub root: PathBuf,
    pub home: PathBuf,
    pub runtime: RwLock<bootstrap::WorkspaceRuntime>,
}

pub struct AcpSession {
    pub id: String,
    pub workspace: Arc<WorkspaceContext>,
    pub cwd: PathBuf,
    pub runner: Arc<SessionRunner>,
    pub reviewer: Arc<ModelReviewer>,
    pub reviewer_follows_main: bool,
    pub closed: Arc<AtomicBool>,
    pub cancelled: Arc<AtomicBool>,
    pub turn_state: StdMutex<TurnQueueState>,
    pub turn_notify: Notify,
    next_interaction_id: AtomicU64,
    pending_permissions: StdMutex<HashMap<u64, AnswerReplySender>>,
    pending_questions: StdMutex<HashMap<u64, QuestionReplySender>>,
    next_msg_id: AtomicU64,
}

pub struct TurnQueueState {
    pub active: bool,
    pub foreground_work: bool,
    pub cancelled: bool,
    pub cancel_epoch: u64,
    pub held_prompts: VecDeque<u64>,
    pub next_ticket: u64,
}

pub enum PromptSlot {
    Immediate,
    Held { ticket: u64, cancel_epoch: u64 },
}

pub enum PromptRunOutcome {
    Completed,
    Cancelled,
    CommandOutput { text: String },
}

pub struct OpenedSession {
    pub session: Arc<AcpSession>,
    pub permissions: mpsc::UnboundedReceiver<OwnedPermissionRequest>,
    pub questions: mpsc::UnboundedReceiver<OwnedQuestionRequest>,
    pub updates: mpsc::UnboundedReceiver<DomainUpdate>,
}

struct UnconfiguredProvider {
    reason: String,
}

#[async_trait::async_trait]
impl Provider for UnconfiguredProvider {
    async fn complete(
        &self,
        _request: &ModelRequest,
    ) -> std::result::Result<ModelResponse, ProviderError> {
        Err(ProviderError::authentication("lh", self.reason.clone()))
    }
}

fn session_not_found_error(id: &str) -> Error {
    Error::new(
        -32002,
        rust_i18n::t!(strings::ERROR_RESOURCE_NOT_FOUND).as_ref(),
    )
    .data(serde_json::json!({ "sessionId": id }))
}

impl AcpHost {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(HostState {
                workspaces: HashMap::new(),
                sessions: HashMap::new(),
                system_sections: HashMap::new(),
            }),
        }
    }

    pub async fn workspace_for(&self, cwd: &Path) -> Result<Arc<WorkspaceContext>> {
        if !cwd.is_absolute() {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_CWD_ABSOLUTE).to_string()));
        }
        let root = lh_core::resolve_workspace_root(cwd)
            .map_err(|error| Error::invalid_params().data(error.to_string()))?;
        if !root.is_dir() {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_WORKSPACE_MISSING).to_string()));
        }
        lh_core::ensure_state_tree(&root)
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        {
            let guard = self.state.lock().await;
            if let Some(existing) = guard.workspaces.get(&root) {
                return Ok(Arc::clone(existing));
            }
        }
        let built = Arc::new(open_workspace_context(root.clone()).await?);
        let mut guard = self.state.lock().await;
        Ok(Arc::clone(guard.workspaces.entry(root).or_insert(built)))
    }

    pub async fn list_sessions(&self, cwd: Option<&Path>) -> Result<Vec<SessionListing>> {
        let dir = match cwd {
            Some(path) => {
                if !path.is_absolute() {
                    return Err(Error::invalid_params()
                        .data(rust_i18n::t!(strings::ERROR_CWD_ABSOLUTE).to_string()));
                }
                lh_core::resolve_workspace_root(path)
                    .map_err(|error| Error::invalid_params().data(error.to_string()))?
            }
            None => {
                let current = std::env::current_dir()
                    .map_err(|error| Error::internal_error().data(error.to_string()))?;
                lh_core::resolve_workspace_root(&current)
                    .map_err(|error| Error::invalid_params().data(error.to_string()))?
            }
        };
        if !lh_core::sessions_directory(&dir).is_dir() {
            return Ok(Vec::new());
        }
        Ok(bootstrap::list_sessions(&dir).await)
    }

    pub async fn create_session(
        &self,
        cwd: &Path,
        elicitation_supported: bool,
        system_sections: Option<Vec<String>>,
    ) -> Result<OpenedSession> {
        let workspace = self.workspace_for(cwd).await?;
        let raw_id = format!("s-{}-{}", now_ms().0, uuid::Uuid::new_v4().simple());
        let session_id = SessionId::new(&raw_id)
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        self.open_session_internal(
            workspace,
            cwd.to_path_buf(),
            session_id,
            elicitation_supported,
            None,
            system_sections,
        )
        .await
    }

    pub async fn attach_existing_session(
        &self,
        raw_id: &str,
        cwd: &Path,
        elicitation_supported: bool,
        system_sections: Option<Vec<String>>,
    ) -> Result<OpenedSession> {
        let session_id = SessionId::new(raw_id)
            .map_err(|error| Error::invalid_params().data(error.to_string()))?;
        {
            let guard = self.state.lock().await;
            if guard.sessions.contains_key(raw_id) {
                return Err(Error::invalid_params().data(
                    rust_i18n::t!(strings::ERROR_SESSION_ALREADY_ATTACHED, id = raw_id).to_string(),
                ));
            }
        }
        let workspace = self.workspace_for(cwd).await?;
        let existing = bootstrap::open_read_only_existing_session(&workspace.root, &session_id)
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        let Some(ro) = existing else {
            return Err(session_not_found_error(raw_id));
        };
        let meta = ro
            .metadata()
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        drop(ro);
        if meta.parent.is_some() {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_CHILD_ATTACH, id = raw_id).to_string()));
        }
        let session_model = meta.model.filter(|model| !model.trim().is_empty());
        self.open_session_internal(
            workspace,
            cwd.to_path_buf(),
            session_id,
            elicitation_supported,
            session_model,
            system_sections,
        )
        .await
    }

    pub async fn fork_session(
        &self,
        raw_id: &str,
        cwd: &Path,
        elicitation_supported: bool,
        system_sections: Option<Vec<String>>,
    ) -> Result<OpenedSession> {
        let source_id = SessionId::new(raw_id)
            .map_err(|error| Error::invalid_params().data(error.to_string()))?;
        let workspace = self.workspace_for(cwd).await?;
        let existing = bootstrap::open_read_only_existing_session(&workspace.root, &source_id)
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        let Some(ro) = existing else {
            return Err(session_not_found_error(raw_id));
        };
        let meta = ro
            .metadata()
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        drop(ro);
        if meta.parent.is_some() {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_CHILD_FORK, id = raw_id).to_string()));
        }
        let inherited = if system_sections.is_none() {
            let guard = self.state.lock().await;
            guard
                .system_sections
                .get(&(workspace.root.clone(), raw_id.to_owned()))
                .cloned()
        } else {
            None
        };
        let session_model = meta.model.filter(|model| !model.trim().is_empty());
        let fork_id = bootstrap::fork_session(&workspace.root, &source_id, now_ms())
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        self.open_session_internal(
            workspace,
            cwd.to_path_buf(),
            fork_id,
            elicitation_supported,
            session_model,
            system_sections.or(inherited),
        )
        .await
    }

    async fn open_session_internal(
        &self,
        workspace: Arc<WorkspaceContext>,
        cwd: PathBuf,
        session_id: SessionId,
        elicitation_supported: bool,
        session_model: Option<String>,
        system_sections: Option<Vec<String>>,
    ) -> Result<OpenedSession> {
        let sections_key = (workspace.root.clone(), session_id.as_str().to_owned());
        let effective_sections = match system_sections {
            Some(sections) => sections,
            None => {
                let guard = self.state.lock().await;
                guard
                    .system_sections
                    .get(&sections_key)
                    .cloned()
                    .unwrap_or_default()
            }
        };
        let (perm_tx, perm_rx) = mpsc::unbounded_channel();
        let (quest_tx, quest_rx) = mpsc::unbounded_channel();
        let (updates_tx, updates_rx) = mpsc::unbounded_channel();
        let closed = Arc::new(AtomicBool::new(false));
        let answerer = Arc::new(AcpAnswerer::new(perm_tx, Arc::clone(&closed)));
        let asker = Arc::new(AcpAsker::new(
            elicitation_supported,
            quest_tx,
            Arc::clone(&closed),
        ));
        let event_sink: Arc<dyn EventSink> = Arc::new(DomainEventSink::new(updates_tx));

        let (runner, reviewer, reviewer_follows_main) = {
            let runtime = workspace.runtime.read().await;
            let SessionControlParts {
                capabilities,
                reviewer,
                reviewer_follows_main,
            } = build_session_control_parts(
                &runtime,
                Some(cwd.clone()),
                answerer,
                asker,
                event_sink,
                session_model.as_deref(),
            );
            let runner = runtime
                .open_runner(&session_id, capabilities, now_ms())
                .await
                .map(|runner| runner.with_extra_system_sections(effective_sections.clone()))
                .map_err(|error| match error {
                    TurnLoopError::Busy { .. } => Error::invalid_params().data(
                        rust_i18n::t!(
                            strings::ERROR_SESSION_ALREADY_OPEN,
                            id = session_id.as_str()
                        )
                        .to_string(),
                    ),
                    other @ TurnLoopError::SessionLockedByAnotherProcess { .. } => {
                        Error::invalid_params().data(other.to_string())
                    }
                    other => Error::internal_error().data(other.to_string()),
                })?;
            (runner, reviewer, reviewer_follows_main)
        };

        let session = Arc::new(AcpSession {
            id: session_id.as_str().to_owned(),
            workspace,
            cwd,
            runner: Arc::new(runner),
            reviewer,
            reviewer_follows_main,
            closed,
            cancelled: Arc::new(AtomicBool::new(false)),
            turn_state: StdMutex::new(TurnQueueState {
                active: true,
                foreground_work: false,
                cancelled: false,
                cancel_epoch: 0,
                held_prompts: VecDeque::new(),
                next_ticket: 0,
            }),
            turn_notify: Notify::new(),
            next_interaction_id: AtomicU64::new(0),
            pending_permissions: StdMutex::new(HashMap::new()),
            pending_questions: StdMutex::new(HashMap::new()),
            next_msg_id: AtomicU64::new(0),
        });

        let mut guard = self.state.lock().await;
        if guard.sessions.contains_key(&session.id) {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_SESSION_ATTACHED).to_string()));
        }
        guard
            .sessions
            .insert(session.id.clone(), Arc::clone(&session));
        if effective_sections.is_empty() {
            guard.system_sections.remove(&sections_key);
        } else {
            guard
                .system_sections
                .insert(sections_key, effective_sections);
        }
        Ok(OpenedSession {
            session,
            permissions: perm_rx,
            questions: quest_rx,
            updates: updates_rx,
        })
    }

    pub async fn get_session(&self, id: &str) -> Result<Arc<AcpSession>> {
        let guard = self.state.lock().await;
        guard
            .sessions
            .get(id)
            .cloned()
            .ok_or_else(|| session_not_found_error(id))
    }

    pub async fn close_session(&self, id: &str) -> Result<bool> {
        let removed = {
            let mut guard = self.state.lock().await;
            guard.sessions.remove(id)
        };
        let existed = removed.is_some();
        if let Some(session) = removed {
            let workspace_root = session.workspace.root.clone();
            session.fail_closed_shutdown().await;
            drop(session);
            if let Ok(session_id) = SessionId::new(id) {
                let _ = tokio::time::timeout(
                    std::time::Duration::from_secs(2),
                    bootstrap::wait_session_ownership_released(&workspace_root, &session_id),
                )
                .await;
            }
        }
        Ok(existed)
    }

    pub async fn logout_all(&self) -> Result<()> {
        let home = paths::home();
        let auth = bootstrap::open_auth_database(&home);
        let credentials = bootstrap::open_credential_store(auth);
        credentials
            .clear_all()
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        Ok(())
    }

    pub async fn shutdown_all(&self) {
        let (sessions, workspaces): (Vec<Arc<AcpSession>>, Vec<Arc<WorkspaceContext>>) = {
            let mut guard = self.state.lock().await;
            let sessions = guard.sessions.drain().map(|(_, s)| s).collect();
            let workspaces = guard.workspaces.drain().map(|(_, w)| w).collect();
            (sessions, workspaces)
        };
        for session in sessions {
            session.fail_closed_shutdown().await;
        }
        for workspace in workspaces {
            workspace.runtime.read().await.close_extensions().await;
        }
    }
}

impl AcpSession {
    pub async fn skill_catalog(&self) -> lh_core::SkillCatalog {
        let root = self.workspace.root.clone();
        let cwd = self.cwd.clone();
        let home = self.workspace.home.clone();
        tokio::task::spawn_blocking(move || {
            bootstrap::discover_skills(&root, Some(&cwd), Some(&home))
        })
        .await
        .unwrap_or_default()
    }

    pub fn track_permission(&self, request: &OwnedPermissionRequest) -> u64 {
        let id = self.next_interaction_id.fetch_add(1, Ordering::Relaxed) + 1;
        self.pending_permissions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id, Arc::clone(&request.responder));
        id
    }

    pub fn release_permission(&self, id: u64) {
        self.pending_permissions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&id);
    }

    pub fn track_question(&self, request: &OwnedQuestionRequest) -> u64 {
        let id = self.next_interaction_id.fetch_add(1, Ordering::Relaxed) + 1;
        self.pending_questions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id, Arc::clone(&request.responder));
        id
    }

    pub fn release_question(&self, id: u64) {
        self.pending_questions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&id);
    }

    pub fn cancel_pending_interactions(&self) {
        let permissions = std::mem::take(
            &mut *self
                .pending_permissions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for (_, slot) in permissions {
            if let Some(tx) = slot
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take()
            {
                let _ = tx.send(Err(lh_core::AnswerError::new(
                    rust_i18n::t!(strings::ERROR_CANCELLED).as_ref(),
                )));
            }
        }
        let questions = std::mem::take(
            &mut *self
                .pending_questions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for (_, slot) in questions {
            if let Some(tx) = slot
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take()
            {
                let _ = tx.send(Err(QuestionError::new(
                    rust_i18n::t!(strings::ERROR_CANCELLED).as_ref(),
                )));
            }
        }
    }

    pub fn request_cancel(&self) {
        {
            let mut state = self
                .turn_state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            self.cancelled.store(true, Ordering::Relaxed);
            self.runner.interrupt().request();
            state.cancelled = true;
            state.cancel_epoch += 1;
        }
        self.cancel_pending_interactions();
        self.turn_notify.notify_waiters();
    }

    pub async fn fail_closed_shutdown(&self) {
        self.closed.store(true, Ordering::Relaxed);
        self.request_cancel();
        {
            let mut state = self
                .turn_state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.active = false;
        }
        self.turn_notify.notify_waiters();
        self.runner.terminate_background(now_ms()).await;
        self.runner.end_session().await;
    }

    pub fn admit_prompt_slot(&self) -> PromptSlot {
        let mut state = self
            .turn_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.foreground_work || !state.held_prompts.is_empty() {
            let ticket = state.next_ticket;
            state.next_ticket += 1;
            state.held_prompts.push_back(ticket);
            PromptSlot::Held {
                ticket,
                cancel_epoch: state.cancel_epoch,
            }
        } else {
            state.foreground_work = true;
            state.cancelled = false;
            self.runner.interrupt().reset();
            self.cancelled.store(false, Ordering::Relaxed);
            PromptSlot::Immediate
        }
    }

    pub async fn wait_for_turn_slot(&self, ticket: u64, cancel_epoch: u64) -> Result<()> {
        loop {
            let notified = self.turn_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut state = self
                    .turn_state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if !state.active || state.cancel_epoch != cancel_epoch {
                    state.held_prompts.retain(|held| *held != ticket);
                    drop(state);
                    self.turn_notify.notify_waiters();
                    return Err(Error::request_cancelled());
                }
                if !state.foreground_work && state.held_prompts.front() == Some(&ticket) {
                    state.held_prompts.pop_front();
                    state.foreground_work = true;
                    state.cancelled = false;
                    self.runner.interrupt().reset();
                    self.cancelled.store(false, Ordering::Relaxed);
                    return Ok(());
                }
            }
            notified.await;
        }
    }

    pub fn foreground_active(&self) -> bool {
        let state = self
            .turn_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.active && state.foreground_work
    }

    pub async fn steer_prompt_text(&self, prompt: &str) -> Result<bool> {
        if prompt.trim().is_empty() {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_PROMPT_EMPTY).to_string()));
        }
        if !self.foreground_active() {
            return Ok(false);
        }
        self.runner
            .submit_if_active(prompt, now_ms())
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))
            .map(|input| input.is_some())
    }

    pub fn finish_foreground_work(&self) -> bool {
        let cancelled = {
            let mut state = self
                .turn_state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let was_cancelled = state.cancelled || self.cancelled.load(Ordering::Relaxed);
            state.foreground_work = false;
            state.cancelled = false;
            self.cancelled.store(false, Ordering::Relaxed);
            was_cancelled
        };
        self.turn_notify.notify_waiters();
        cancelled
    }

    pub fn next_message_id(&self, prefix: &str) -> String {
        let seq = self.next_msg_id.fetch_add(1, Ordering::Relaxed) + 1;
        format!("{prefix}-{seq}")
    }

    pub fn current_mode(&self) -> ApprovalMode {
        self.runner.approval_mode()
    }

    pub async fn config_options(&self) -> Vec<ConfigOptionIr> {
        let mode = self.runner.approval_mode();
        let current_model = self.runner.model();
        let thinking = self.runner.thinking();
        let (providers, catalog, credentials) = {
            let runtime = self.workspace.runtime.read().await;
            (
                runtime.providers().clone(),
                runtime.catalog_store().clone(),
                runtime.credentials().clone(),
            )
        };
        let models =
            collect_model_choices(&current_model, &providers, &catalog, &credentials).await;
        let thought_levels = thinking_levels_for_model(&current_model, &providers, &catalog).await;
        build_config_options(
            mode,
            cfg!(feature = "bundled"),
            &current_model,
            &models,
            thinking,
            &thought_levels,
        )
    }

    pub async fn refresh_stale_catalogs(&self) -> bool {
        let (fetcher, providers, catalog, credentials) = {
            let runtime = self.workspace.runtime.read().await;
            (
                runtime.catalog_fetcher().clone(),
                runtime.providers().clone(),
                runtime.catalog_store().clone(),
                runtime.credentials().clone(),
            )
        };
        refresh_stale_provider_catalogs(&fetcher, &providers, &catalog, &credentials, now_ms())
            .await
    }

    pub async fn refresh_empty_catalogs(&self) -> bool {
        let (fetcher, providers, catalog, credentials) = {
            let runtime = self.workspace.runtime.read().await;
            (
                runtime.catalog_fetcher().clone(),
                runtime.providers().clone(),
                runtime.catalog_store().clone(),
                runtime.credentials().clone(),
            )
        };
        refresh_empty_provider_catalogs(&fetcher, &providers, &catalog, &credentials, now_ms())
            .await
    }

    pub async fn refresh_empty_catalogs_briefly(&self) {
        let _ = tokio::time::timeout(
            std::time::Duration::from_millis(1800),
            self.refresh_empty_catalogs(),
        )
        .await;
    }

    pub async fn set_mode_id(&self, mode_id: &str) -> Result<ApprovalMode> {
        let Some(mode) = parse_mode_id(mode_id, cfg!(feature = "bundled")) else {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_UNKNOWN_MODE, mode = mode_id).to_string()));
        };
        {
            let mut runtime = self.workspace.runtime.write().await;
            runtime
                .configuration_mut()
                .set(
                    ApprovalModeKey::NAME,
                    mode.as_str(),
                    WriteScope::Project,
                    now_ms(),
                )
                .await
                .map_err(|error| Error::internal_error().data(error.to_string()))?;
            runtime.sync_shared_configuration();
        }
        self.runner.observe_mode(now_ms());
        Ok(mode)
    }

    pub async fn set_model_id(&self, model_id: &str) -> Result<()> {
        let Some(reference) = ModelReference::parse(model_id) else {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_INVALID_MODEL, model = model_id).to_string()));
        };
        let (declaration, factory, credentials) = {
            let runtime = self.workspace.runtime.read().await;
            let (declaration, _) = runtime
                .providers()
                .resolve_model(&reference)
                .map_err(|error| Error::invalid_params().data(error.to_string()))?;
            (
                declaration.clone(),
                runtime.provider_factory().clone(),
                runtime.credentials().clone(),
            )
        };
        if !credential_present(&declaration, &credentials).await {
            return Err(Error::invalid_params().data(
                rust_i18n::t!(
                    strings::ERROR_PROVIDER_NO_CREDENTIAL,
                    provider = declaration.id.as_str()
                )
                .to_string(),
            ));
        }
        let resolved = factory
            .resolve(&reference)
            .map_err(|error| Error::invalid_params().data(error.to_string()))?;
        self.runner
            .set_model(model_id, now_ms())
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        self.runner.set_provider(Arc::clone(&resolved.provider));
        if self.reviewer_follows_main {
            self.reviewer.set_provider(resolved.provider);
            self.reviewer.set_model(model_id);
        }
        Ok(())
    }

    pub async fn set_thought_level_id(&self, level_id: &str) -> Result<()> {
        let current_model = self.runner.model();
        let (providers, catalog) = {
            let runtime = self.workspace.runtime.read().await;
            (runtime.providers().clone(), runtime.catalog_store().clone())
        };
        let levels = thinking_levels_for_model(&current_model, &providers, &catalog).await;
        let Some(thinking) = parse_thought_level_id(level_id, &levels) else {
            let supported = if levels.is_empty() {
                rust_i18n::t!(strings::THOUGHT_LEVELS_OFF_ONLY).to_string()
            } else {
                rust_i18n::t!(strings::THOUGHT_LEVELS_LIST, levels = levels.join(", ")).to_string()
            };
            return Err(Error::invalid_params().data(
                rust_i18n::t!(
                    strings::ERROR_INVALID_THOUGHT_LEVEL,
                    level = level_id,
                    supported = supported.as_str()
                )
                .to_string(),
            ));
        };
        {
            let mut runtime = self.workspace.runtime.write().await;
            runtime
                .configuration_mut()
                .set(
                    ThinkingKey::NAME,
                    &thinking.to_string(),
                    WriteScope::Project,
                    now_ms(),
                )
                .await
                .map_err(|error| Error::internal_error().data(error.to_string()))?;
            runtime.sync_shared_configuration();
        }
        self.runner.set_thinking(thinking);
        Ok(())
    }

    pub async fn reload_workspace(&self) -> Result<String> {
        let mut runtime = self.workspace.runtime.write().await;
        runtime
            .reload_extensions(
                &[],
                Vec::new(),
                &FailClosedTrust,
                Arc::new(AtomicBool::new(false)),
                now_ms(),
            )
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        let ext_count = runtime.extensions().extensions.len();
        let provider_count = runtime.providers().declarations().count();
        let error_count = runtime.extensions().errors.len() + runtime.provider_errors().len();
        if error_count == 0 {
            Ok(rust_i18n::t!(
                strings::RELOADED,
                extensions = ext_count.to_string(),
                providers = provider_count.to_string()
            )
            .to_string())
        } else {
            Ok(rust_i18n::t!(
                strings::RELOADED_WARNINGS,
                extensions = ext_count.to_string(),
                providers = provider_count.to_string(),
                warnings = error_count.to_string()
            )
            .to_string())
        }
    }

    pub async fn config_summary(&self) -> String {
        let runtime = self.workspace.runtime.read().await;
        let config = runtime.shared_configuration().get();
        let model = self.runner.model();
        let model_display = if model.is_empty() {
            rust_i18n::t!(strings::CONFIG_UNSET).to_string()
        } else {
            model.clone()
        };
        let levels =
            thinking_levels_for_model(&model, runtime.providers(), runtime.catalog_store()).await;
        let effort = thinking_to_level_id(self.runner.thinking(), &levels);
        let protocol = ProtocolKey::resolve(&config).as_str();
        let mode = self.runner.approval_mode().as_str();
        let edit_mode = EditModeKey::resolve(&config).as_str();
        let mut provider_ids: Vec<&str> = runtime
            .providers()
            .declarations()
            .map(|decl| decl.id.as_str())
            .collect();
        provider_ids.sort();
        let providers = if provider_ids.is_empty() {
            rust_i18n::t!(strings::CONFIG_NONE).to_string()
        } else {
            provider_ids.join(", ")
        };
        rust_i18n::t!(
            strings::CONFIG_SUMMARY,
            model = model_display.as_str(),
            effort = effort.as_str(),
            protocol = protocol,
            mode = mode,
            edit_mode = edit_mode,
            providers = providers.as_str()
        )
        .to_string()
    }

    pub async fn active_entries(&self) -> Result<Vec<MessageEntry>> {
        self.runner
            .active_branch_entries()
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))
    }

    pub async fn active_plan(&self) -> Result<Vec<PlanEntry>> {
        self.runner
            .plan()
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))
    }

    pub async fn usage_snapshot(&self) -> Option<UsageSnapshot> {
        let report = self.runner.context_report().await.ok()?;
        let totals = self.runner.usage_totals().await.ok()?;
        let used = report
            .baseline
            .as_ref()
            .map(|b| {
                b.reported.uncached_input
                    + b.reported.cache_read
                    + b.reported.cache_write
                    + b.reported.output
            })
            .unwrap_or_else(|| {
                [
                    totals.turn,
                    totals.side,
                    totals.summary,
                    totals.deep_research,
                ]
                .iter()
                .map(|k| k.reported)
                .sum()
            });
        let size = report.window.unwrap_or(0);
        Some(UsageSnapshot { used, size })
    }

    pub async fn run_prompt_text(&self, prompt: &str) -> Result<PromptRunOutcome> {
        if prompt.trim().is_empty() {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_PROMPT_EMPTY).to_string()));
        }
        if prompt.trim_start().starts_with('/') {
            return match try_execute_slash(prompt, self, now_ms()).await {
                SlashDisposition::NotSlash => self.execute_model_turn(prompt).await,
                SlashDisposition::Handled { output } => {
                    Ok(PromptRunOutcome::CommandOutput { text: output })
                }
                SlashDisposition::Failed { message } => Err(Error::invalid_params().data(message)),
                SlashDisposition::ForwardPrompt { text } => self.execute_model_turn(&text).await,
            };
        }
        self.execute_model_turn(prompt).await
    }

    async fn execute_model_turn(&self, prompt: &str) -> Result<PromptRunOutcome> {
        self.runner
            .submit(prompt, now_ms())
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        match self.runner.run_turns(&mut now_ms).await {
            Ok(_) => Ok(PromptRunOutcome::Completed),
            Err(TurnLoopError::Interrupted) => Ok(PromptRunOutcome::Cancelled),
            Err(error) => Err(Error::internal_error().data(error.to_string())),
        }
    }
}

async fn open_workspace_context(root: PathBuf) -> Result<WorkspaceContext> {
    let home = paths::home();
    let home_for_sync = home.clone();
    let _ = tokio::task::spawn_blocking(move || ensure_auto_installed(&home_for_sync)).await;
    let runtime = bootstrap::WorkspaceRuntime::open(
        root.clone(),
        home.clone(),
        &[],
        Vec::new(),
        &FailClosedTrust,
        Arc::new(AtomicBool::new(false)),
        now_ms(),
    )
    .await
    .map_err(|error| Error::internal_error().data(error.to_string()))?;
    Ok(WorkspaceContext {
        root,
        home,
        runtime: RwLock::new(runtime),
    })
}

struct ResolvedRuntimeProviders {
    provider: Arc<dyn Provider>,
    model: String,
    apply_provider: Option<Arc<dyn Provider>>,
    apply_model: Option<String>,
}

fn resolve_runtime_providers(
    runtime: &bootstrap::WorkspaceRuntime,
    configuration: &lh_core::Configuration,
    default_model: Option<&str>,
) -> ResolvedRuntimeProviders {
    let Some(reference) = default_model.and_then(ModelReference::parse) else {
        return ResolvedRuntimeProviders {
            provider: Arc::new(UnconfiguredProvider {
                reason: rust_i18n::t!(strings::ERROR_NO_MODEL).to_string(),
            }),
            model: String::new(),
            apply_provider: None,
            apply_model: None,
        };
    };
    let built = match runtime.provider_factory().resolve(&reference) {
        Ok(resolved) => resolved.provider,
        Err(error) => {
            return ResolvedRuntimeProviders {
                provider: Arc::new(UnconfiguredProvider {
                    reason: error.to_string(),
                }),
                model: reference.as_str().to_owned(),
                apply_provider: None,
                apply_model: None,
            };
        }
    };
    let apply = ApplyModelKey::resolve(configuration).and_then(|apply_ref| {
        let resolved = runtime.provider_factory().resolve(&apply_ref).ok()?;
        Some((resolved.provider, apply_ref.as_str().to_owned()))
    });
    ResolvedRuntimeProviders {
        provider: built,
        model: reference.as_str().to_owned(),
        apply_provider: apply.as_ref().map(|(p, _)| Arc::clone(p)),
        apply_model: apply.map(|(_, m)| m),
    }
}

struct SessionControlParts {
    capabilities: SessionCapabilities,
    reviewer: Arc<ModelReviewer>,
    reviewer_follows_main: bool,
}

fn build_session_control_parts(
    runtime: &bootstrap::WorkspaceRuntime,
    current_dir: Option<PathBuf>,
    answerer: Arc<AcpAnswerer>,
    asker: Arc<AcpAsker>,
    events: Arc<dyn EventSink>,
    session_model: Option<&str>,
) -> SessionControlParts {
    let configuration = runtime.shared_configuration().get();
    let configured_model = ModelKey::resolve(&configuration).map(|r| r.as_str().to_owned());
    let default_model = session_model
        .filter(|model| !model.trim().is_empty())
        .map(str::to_owned)
        .or(configured_model);
    let thinking = ThinkingKey::resolve(&configuration).as_f64();

    let ResolvedRuntimeProviders {
        provider,
        model,
        apply_provider,
        apply_model,
    } = resolve_runtime_providers(runtime, &configuration, default_model.as_deref());
    let reviewer_effort = ReviewerEffortKey::resolve(&configuration).as_f64();
    let configured_reviewer = ReviewerModelKey::resolve(&configuration);
    let (reviewer_provider, reviewer_model, reviewer_follows_main) = match configured_reviewer {
        Some(reference) => {
            let reviewer_provider = runtime
                .provider_factory()
                .resolve(&reference)
                .map(|resolved| resolved.provider)
                .unwrap_or_else(|_| Arc::clone(&provider));
            (reviewer_provider, reference.as_str().to_owned(), false)
        }
        None => (Arc::clone(&provider), model.clone(), true),
    };
    let reviewer = Arc::new(ModelReviewer::new(
        reviewer_provider,
        reviewer_model,
        reviewer_effort,
    ));

    SessionControlParts {
        capabilities: SessionCapabilities {
            provider,
            reviewer: reviewer.clone(),
            answerer,
            asker,
            tools: ToolRegistry::new(),
            extensions: Some(lh_core::ExtensionRequest {
                home: runtime.home().to_path_buf(),
                explicit_paths: Vec::new(),
                trust: Arc::new(FailClosedTrust),
            }),
            current_dir,
            events,
            model,
            thinking,
            configuration: runtime.shared_configuration(),
            catalog: runtime.catalog_store().clone(),
            apply_provider,
            apply_model,
            provider_factory: Some(runtime.provider_factory().clone()),
        },
        reviewer,
        reviewer_follows_main,
    }
}
