use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use agent_client_protocol::{Agent, ConnectTo, Error, Result, Stdio, v1, v2};
use lh_core::{
    ApplyModelKey, ApprovalMode, ApprovalModeKey, CatalogFetcher, CatalogStore, ConfigurationKey,
    ConfigurationWriter, CredentialStore, EventSink, FailClosedTrust, KeyEntry, MessageEntry,
    ModelKey, ModelReference, ModelRequest, ModelResponse, ModelReviewer, OpenAiLogin, PlanEntry,
    Provider, ProviderError, ProviderSet, QuestionError, ReviewerEffortKey,
    ReviewerModelKey, SessionCapabilities, SessionId, SessionListing, SessionRunner,
    SharedConfiguration, ThinkingKey, ToolRegistry, TurnLoopError, WriteScope, bootstrap,
};
use tokio::sync::{Mutex, Notify, mpsc};

use crate::{engine::now_ms, paths};

use super::{
    capabilities::SESSION_PLAN_ID,
    commands::{SlashContext, SlashDisposition, try_execute_slash},
    config_options::{
        build_v1_config_options, build_v1_mode_state, build_v2_config_options,
        collect_model_choices, parse_mode_id,
    },
    elicitation::{AcpAsker, OwnedQuestionRequest, QuestionReplySender},
    permissions::{AcpAnswerer, AnswerReplySender, OwnedPermissionRequest},
    projection::{AcpEventSink, AcpUpdateTarget, ReplayOptions, v1_usage_update, v2_usage_update},
    v1 as acp_v1, v2 as acp_v2,
};

static ACP_SESSION_COUNTER: AtomicU64 = AtomicU64::new(0);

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
            eprintln!("lh acp error: {error}");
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
}

pub struct WorkspaceContext {
    pub root: PathBuf,
    pub home: PathBuf,
    pub project: bootstrap::ProjectDatabase,
    pub credentials: CredentialStore,
    pub catalog: CatalogFetcher,
    pub catalog_store: CatalogStore,
    pub login: OpenAiLogin,
    pub providers: ProviderSet,
    pub writer: Mutex<ConfigurationWriter>,
    pub shared_configuration: SharedConfiguration,
}

pub struct AcpSession {
    pub id: String,
    pub workspace: Arc<WorkspaceContext>,
    pub cwd: PathBuf,
    pub runner: Arc<SessionRunner>,
    pub closed: Arc<AtomicBool>,
    pub cancelled: Arc<AtomicBool>,
    pub turn_state: StdMutex<TurnQueueState>,
    pub turn_notify: Notify,
    pending_permissions: StdMutex<Vec<AnswerReplySender>>,
    pending_questions: StdMutex<Vec<QuestionReplySender>>,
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

pub enum SessionBridgePipes {
    V1 {
        updates_tx: mpsc::UnboundedSender<v1::schema::SessionUpdate>,
        updates_rx: mpsc::UnboundedReceiver<v1::schema::SessionUpdate>,
        options: ReplayOptions,
    },
    V2 {
        updates_tx: mpsc::UnboundedSender<v2::schema::SessionUpdate>,
        updates_rx: mpsc::UnboundedReceiver<v2::schema::SessionUpdate>,
    },
}

struct UnconfiguredProvider {
    reason: String,
}

#[async_trait::async_trait]
impl Provider for UnconfiguredProvider {
    async fn complete(&self, _request: &ModelRequest) -> std::result::Result<ModelResponse, ProviderError> {
        Err(ProviderError::authentication("lh", self.reason.clone()))
    }
}

impl AcpHost {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(HostState {
                workspaces: HashMap::new(),
                sessions: HashMap::new(),
            }),
        }
    }

    pub async fn workspace_for(&self, cwd: &Path) -> Result<Arc<WorkspaceContext>> {
        if !cwd.is_absolute() {
            return Err(Error::invalid_params().data("cwd must be an absolute path"));
        }
        let root = lh_core::resolve_workspace_root(cwd)
            .map_err(|error| Error::invalid_params().data(error.to_string()))?;
        if !root.is_dir() {
            return Err(Error::invalid_params().data("workspace directory does not exist"));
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
        Ok(Arc::clone(
            guard.workspaces.entry(root).or_insert(built),
        ))
    }

    pub async fn list_sessions(&self, cwd: Option<&Path>) -> Result<Vec<SessionListing>> {
        let dir = match cwd {
            Some(path) => {
                if !path.is_absolute() {
                    return Err(Error::invalid_params().data("cwd must be an absolute path"));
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
        pipes: SessionBridgePipes,
    ) -> Result<(
        Arc<AcpSession>,
        mpsc::UnboundedReceiver<OwnedPermissionRequest>,
        mpsc::UnboundedReceiver<OwnedQuestionRequest>,
        BridgeStreams,
    )> {
        let workspace = self.workspace_for(cwd).await?;
        let seq = ACP_SESSION_COUNTER.fetch_add(1, Ordering::Relaxed);
        let raw_id = format!("s-{}-{seq}", now_ms().0);
        let session_id = SessionId::new(&raw_id)
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        self.open_session_internal(
            workspace,
            cwd.to_path_buf(),
            session_id,
            elicitation_supported,
            pipes,
        )
        .await
    }

    pub async fn attach_existing_session(
        &self,
        raw_id: &str,
        cwd: &Path,
        elicitation_supported: bool,
        pipes: SessionBridgePipes,
    ) -> Result<(
        Arc<AcpSession>,
        mpsc::UnboundedReceiver<OwnedPermissionRequest>,
        mpsc::UnboundedReceiver<OwnedQuestionRequest>,
        BridgeStreams,
    )> {
        let session_id = SessionId::new(raw_id)
            .map_err(|error| Error::invalid_params().data(error.to_string()))?;
        {
            let guard = self.state.lock().await;
            if guard.sessions.contains_key(raw_id) {
                return Err(Error::invalid_params().data(format!(
                    "session `{raw_id}` is already attached"
                )));
            }
        }
        let workspace = self.workspace_for(cwd).await?;
        let existing = bootstrap::open_read_only_existing_session(&workspace.root, &session_id)
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        let Some(ro) = existing else {
            return Err(v2::schema::Error::session_not_found(raw_id.to_owned()).into());
        };
        let meta = ro
            .metadata()
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        drop(ro);
        if meta.parent.is_some() {
            return Err(Error::invalid_params().data(format!(
                "child session `{raw_id}` cannot be attached directly"
            )));
        }
        self.open_session_internal(
            workspace,
            cwd.to_path_buf(),
            session_id,
            elicitation_supported,
            pipes,
        )
        .await
    }

    async fn open_session_internal(
        &self,
        workspace: Arc<WorkspaceContext>,
        cwd: PathBuf,
        session_id: SessionId,
        elicitation_supported: bool,
        pipes: SessionBridgePipes,
    ) -> Result<(
        Arc<AcpSession>,
        mpsc::UnboundedReceiver<OwnedPermissionRequest>,
        mpsc::UnboundedReceiver<OwnedQuestionRequest>,
        BridgeStreams,
    )> {
        let (perm_tx, perm_rx) = mpsc::unbounded_channel();
        let (quest_tx, quest_rx) = mpsc::unbounded_channel();
        let closed = Arc::new(AtomicBool::new(false));
        let answerer = Arc::new(AcpAnswerer::new(perm_tx, Arc::clone(&closed)));
        let asker = Arc::new(AcpAsker::new(
            elicitation_supported,
            quest_tx,
            Arc::clone(&closed),
        ));

        let (event_sink, streams): (Arc<dyn EventSink>, BridgeStreams) = match pipes {
            SessionBridgePipes::V1 {
                updates_tx,
                updates_rx,
                options,
            } => (
                Arc::new(AcpEventSink::new(AcpUpdateTarget::V1 {
                    tx: updates_tx,
                    options,
                })),
                BridgeStreams::V1(updates_rx),
            ),
            SessionBridgePipes::V2 {
                updates_tx,
                updates_rx,
            } => (
                Arc::new(AcpEventSink::new(AcpUpdateTarget::V2 { tx: updates_tx })),
                BridgeStreams::V2(updates_rx),
            ),
        };

        let capabilities = build_session_capabilities(
            &workspace,
            Some(cwd.clone()),
            answerer,
            asker,
            event_sink,
        )
        .await?;

        let runner = bootstrap::open_runner(
            &workspace.root,
            workspace.project.clone(),
            &session_id,
            capabilities,
            now_ms(),
        )
        .await
        .map_err(|error| match error {
            TurnLoopError::Busy { .. } => {
                Error::invalid_params().data(format!("session `{}` is already open", session_id.as_str()))
            }
            other => Error::internal_error().data(other.to_string()),
        })?;

        let session = Arc::new(AcpSession {
            id: session_id.as_str().to_owned(),
            workspace,
            cwd,
            runner: Arc::new(runner),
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
            pending_permissions: StdMutex::new(Vec::new()),
            pending_questions: StdMutex::new(Vec::new()),
            next_msg_id: AtomicU64::new(0),
        });

        let mut guard = self.state.lock().await;
        if guard.sessions.contains_key(&session.id) {
            return Err(Error::invalid_params().data("session is already attached"));
        }
        guard
            .sessions
            .insert(session.id.clone(), Arc::clone(&session));
        Ok((session, perm_rx, quest_rx, streams))
    }

    pub async fn get_session(&self, id: &str) -> Result<Arc<AcpSession>> {
        let guard = self.state.lock().await;
        guard
            .sessions
            .get(id)
            .cloned()
            .ok_or_else(|| v2::schema::Error::session_not_found(id.to_owned()).into())
    }

    pub async fn close_session(&self, id: &str) -> Result<Option<Arc<AcpSession>>> {
        let removed = {
            let mut guard = self.state.lock().await;
            guard.sessions.remove(id)
        };
        if let Some(ref session) = removed {
            session.fail_closed_shutdown().await;
        }
        Ok(removed)
    }

    pub async fn shutdown_all(&self) {
        let sessions: Vec<Arc<AcpSession>> = {
            let mut guard = self.state.lock().await;
            guard.sessions.drain().map(|(_, s)| s).collect()
        };
        for session in sessions {
            session.fail_closed_shutdown().await;
        }
    }
}

pub enum BridgeStreams {
    V1(mpsc::UnboundedReceiver<v1::schema::SessionUpdate>),
    V2(mpsc::UnboundedReceiver<v2::schema::SessionUpdate>),
}

impl AcpSession {
    pub fn skill_catalog(&self) -> lh_core::SkillCatalog {
        bootstrap::discover_skills(
            &self.workspace.root,
            Some(&self.cwd),
            Some(&self.workspace.home),
        )
    }

    pub fn track_permission(&self, request: &OwnedPermissionRequest) {
        self.pending_permissions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(Arc::clone(&request.responder));
    }

    pub fn track_question(&self, request: &OwnedQuestionRequest) {
        self.pending_questions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(Arc::clone(&request.responder));
    }

    pub fn cancel_pending_interactions(&self) {
        let permissions = std::mem::take(
            &mut *self
                .pending_permissions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for slot in permissions {
            if let Some(tx) = slot
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take()
            {
                let _ = tx.send(Err(lh_core::AnswerError::new("cancelled")));
            }
        }
        let questions = std::mem::take(
            &mut *self
                .pending_questions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for slot in questions {
            if let Some(tx) = slot
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take()
            {
                let _ = tx.send(Err(QuestionError::new("cancelled")));
            }
        }
    }

    pub fn request_cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.runner.interrupt().request();
        self.cancel_pending_interactions();
        {
            let mut state = self
                .turn_state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.cancelled = true;
            state.cancel_epoch += 1;
        }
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
                    self.cancelled.store(false, Ordering::Relaxed);
                    return Ok(());
                }
            }
            notified.await;
        }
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

    pub fn mode_state_v1(&self) -> v1::schema::SessionModeState {
        let mode = self.runner.approval_mode();
        build_v1_mode_state(mode, cfg!(feature = "bundled"))
    }

    pub fn config_options_v1(&self) -> Vec<v1::schema::SessionConfigOption> {
        let mode = self.runner.approval_mode();
        let current_model = self.runner.model();
        let models = collect_model_choices(&current_model, &self.workspace.providers);
        build_v1_config_options(mode, cfg!(feature = "bundled"), &current_model, &models)
    }

    pub fn config_options_v2(&self) -> Vec<v2::schema::SessionConfigOption> {
        let mode = self.runner.approval_mode();
        let current_model = self.runner.model();
        let models = collect_model_choices(&current_model, &self.workspace.providers);
        build_v2_config_options(mode, cfg!(feature = "bundled"), &current_model, &models)
    }

    pub async fn set_mode_id(&self, mode_id: &str) -> Result<ApprovalMode> {
        let Some(mode) = parse_mode_id(mode_id, cfg!(feature = "bundled")) else {
            return Err(Error::invalid_params().data(format!("unknown permission mode `{mode_id}`")));
        };
        let mut writer = self.workspace.writer.lock().await;
        writer
            .set(
                ApprovalModeKey::NAME,
                mode.as_str(),
                WriteScope::Project,
                now_ms(),
            )
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        self.workspace
            .shared_configuration
            .replace(writer.configuration().clone());
        drop(writer);
        self.runner.observe_mode(now_ms());
        Ok(mode)
    }

    pub async fn set_model_id(&self, model_id: &str) -> Result<()> {
        let Some(reference) = ModelReference::parse(model_id) else {
            return Err(Error::invalid_params().data(format!("invalid model `{model_id}`")));
        };
        self.workspace
            .providers
            .resolve_model(&reference)
            .map_err(|error| Error::invalid_params().data(error.to_string()))?;
        self.runner
            .set_model(model_id, now_ms())
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        Ok(())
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

    pub async fn usage_update_v1(&self) -> Option<v1::schema::SessionUpdate> {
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
                let sum: u64 = [totals.turn, totals.side, totals.summary, totals.research]
                    .iter()
                    .map(|k| k.reported)
                    .sum();
                sum
            });
        let size = report.window.unwrap_or(0);
        Some(v1_usage_update(used, size))
    }

    pub async fn usage_update_v2(&self) -> Option<v2::schema::SessionUpdate> {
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
                let sum: u64 = [totals.turn, totals.side, totals.summary, totals.research]
                    .iter()
                    .map(|k| k.reported)
                    .sum();
                sum
            });
        let size = report.window.unwrap_or(0);
        Some(v2_usage_update(used, size))
    }

    pub async fn run_prompt_text(&self, prompt: &str) -> Result<PromptRunOutcome> {
        if prompt.trim().is_empty() {
            return Err(Error::invalid_params().data("prompt must not be empty"));
        }
        if prompt.trim_start().starts_with('/') {
            let context = SlashContext {
                workspace_root: &self.workspace.root,
                current_dir: &self.cwd,
                home: &self.workspace.home,
            };
            return match try_execute_slash(prompt, &self.runner, now_ms(), context).await {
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

pub enum PromptRunOutcome {
    Completed,
    Cancelled,
    CommandOutput { text: String },
}

pub fn v1_plan_update(entries: &[PlanEntry]) -> v1::schema::SessionUpdate {
    v1::schema::SessionUpdate::Plan(v1::schema::Plan::new(
        entries
            .iter()
            .map(|entry| {
                v1::schema::PlanEntry::new(
                    entry.content.clone(),
                    match entry.priority {
                        lh_core::PlanEntryPriority::High => v1::schema::PlanEntryPriority::High,
                        lh_core::PlanEntryPriority::Medium => v1::schema::PlanEntryPriority::Medium,
                        lh_core::PlanEntryPriority::Low => v1::schema::PlanEntryPriority::Low,
                    },
                    match entry.status {
                        lh_core::PlanEntryStatus::Pending => v1::schema::PlanEntryStatus::Pending,
                        lh_core::PlanEntryStatus::InProgress => {
                            v1::schema::PlanEntryStatus::InProgress
                        }
                        lh_core::PlanEntryStatus::Completed => {
                            v1::schema::PlanEntryStatus::Completed
                        }
                    },
                )
            })
            .collect(),
    ))
}

pub fn v2_plan_update(entries: &[PlanEntry]) -> v2::schema::SessionUpdate {
    v2::schema::SessionUpdate::PlanUpdate(v2::schema::PlanUpdate::new(
        v2::schema::PlanUpdateContent::Items(v2::schema::PlanItems::new(
            SESSION_PLAN_ID,
            entries
                .iter()
                .map(|entry| {
                    v2::schema::PlanEntry::new(
                        entry.content.clone(),
                        match entry.priority {
                            lh_core::PlanEntryPriority::High => v2::schema::PlanEntryPriority::High,
                            lh_core::PlanEntryPriority::Medium => {
                                v2::schema::PlanEntryPriority::Medium
                            }
                            lh_core::PlanEntryPriority::Low => v2::schema::PlanEntryPriority::Low,
                        },
                        match entry.status {
                            lh_core::PlanEntryStatus::Pending => {
                                v2::schema::PlanEntryStatus::Pending
                            }
                            lh_core::PlanEntryStatus::InProgress => {
                                v2::schema::PlanEntryStatus::InProgress
                            }
                            lh_core::PlanEntryStatus::Completed => {
                                v2::schema::PlanEntryStatus::Completed
                            }
                        },
                    )
                })
                .collect(),
        )),
    ))
}

async fn open_workspace_context(root: PathBuf) -> Result<WorkspaceContext> {
    let home = paths::home();
    let project = bootstrap::open_project_database(&root);
    let user = bootstrap::open_user_database(&home);
    let auth = bootstrap::open_auth_database(&home);
    let credentials = bootstrap::open_credential_store(auth);
    let catalog_store = bootstrap::open_catalog_store(&user);
    let extensions = bootstrap::load_extensions(
        &root,
        &home,
        &project,
        &[],
        &FailClosedTrust,
        Arc::new(AtomicBool::new(false)),
        now_ms(),
    )
    .await;
    let (providers, _errors) = bootstrap::build_provider_set(&extensions);
    let catalog = bootstrap::build_catalog_fetcher(&user, &extensions);
    let login = bootstrap::build_openai_login(credentials.clone());
    let frontend_keys: Vec<KeyEntry> = bootstrap::extension_config_keys(&extensions);
    let writer = bootstrap::open_configuration_writer(project.clone(), user.clone(), frontend_keys)
        .await
        .map_err(|error| Error::internal_error().data(error.to_string()))?;
    let shared_configuration = SharedConfiguration::new(writer.configuration().clone());
    Ok(WorkspaceContext {
        root,
        home,
        project,
        credentials,
        catalog,
        catalog_store,
        login,
        providers,
        writer: Mutex::new(writer),
        shared_configuration,
    })
}

struct ResolvedRuntimeProviders {
    provider: Arc<dyn Provider>,
    model: String,
    apply_provider: Option<Arc<dyn Provider>>,
    apply_model: Option<String>,
}

fn resolve_runtime_providers(
    workspace: &WorkspaceContext,
    configuration: &lh_core::Configuration,
    default_model: Option<&str>,
) -> ResolvedRuntimeProviders {
    let Some(reference) = default_model.and_then(ModelReference::parse) else {
        return ResolvedRuntimeProviders {
            provider: Arc::new(UnconfiguredProvider {
                reason: "no model configured; sign in with lh login or set model".to_owned(),
            }),
            model: String::new(),
            apply_provider: None,
            apply_model: None,
        };
    };
    let (declaration, _) = match workspace.providers.resolve_model(&reference) {
        Ok(found) => found,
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
    let built = match bootstrap::build_provider(
        declaration.clone(),
        workspace.credentials.clone(),
        workspace.catalog.clone(),
        workspace.login.clone(),
    ) {
        Ok(built) => Arc::new(built),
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
        let (decl, _) = workspace.providers.resolve_model(&apply_ref).ok()?;
        let built_apply = bootstrap::build_provider(
            decl.clone(),
            workspace.credentials.clone(),
            workspace.catalog.clone(),
            workspace.login.clone(),
        )
        .ok()?;
        Some((
            Arc::new(built_apply) as Arc<dyn Provider>,
            apply_ref.as_str().to_owned(),
        ))
    });
    ResolvedRuntimeProviders {
        provider: built,
        model: reference.as_str().to_owned(),
        apply_provider: apply.as_ref().map(|(p, _)| Arc::clone(p)),
        apply_model: apply.map(|(_, m)| m),
    }
}

async fn build_session_capabilities(
    workspace: &WorkspaceContext,
    current_dir: Option<PathBuf>,
    answerer: Arc<AcpAnswerer>,
    asker: Arc<AcpAsker>,
    events: Arc<dyn EventSink>,
) -> Result<SessionCapabilities> {
    let configuration = workspace.shared_configuration.get();
    let default_model = ModelKey::resolve(&configuration).map(|r| r.as_str().to_owned());
    let thinking = ThinkingKey::resolve(&configuration).as_f64();

    let ResolvedRuntimeProviders {
        provider,
        model,
        apply_provider,
        apply_model,
    } = resolve_runtime_providers(workspace, &configuration, default_model.as_deref());

    let reviewer_reference = ReviewerModelKey::resolve(&configuration)
        .or_else(|| ModelReference::parse(&model));
    let reviewer_provider = match reviewer_reference.as_ref() {
        Some(rev_ref) if Some(rev_ref.as_str()) == Some(model.as_str()) => Arc::clone(&provider),
        Some(rev_ref) => match workspace.providers.resolve_model(rev_ref) {
            Ok((decl, _)) => bootstrap::build_provider(
                decl.clone(),
                workspace.credentials.clone(),
                workspace.catalog.clone(),
                workspace.login.clone(),
            )
            .map(|p| Arc::new(p) as Arc<dyn Provider>)
            .unwrap_or_else(|_| Arc::clone(&provider)),
            Err(_) => Arc::clone(&provider),
        },
        None => Arc::clone(&provider),
    };
    let reviewer = Arc::new(ModelReviewer::new(
        reviewer_provider,
        reviewer_reference
            .as_ref()
            .map(|r| r.as_str().to_owned())
            .unwrap_or_else(|| model.clone()),
        ReviewerEffortKey::resolve(&configuration).as_f64(),
    ));

    Ok(SessionCapabilities {
        provider,
        reviewer,
        answerer,
        asker,
        tools: ToolRegistry::new(),
        extensions: Some(lh_core::ExtensionRequest {
            home: workspace.home.clone(),
            explicit_paths: Vec::new(),
            trust: Arc::new(FailClosedTrust),
        }),
        current_dir,
        events,
        model,
        thinking,
        configuration: workspace.shared_configuration.clone(),
        catalog: workspace.catalog_store.clone(),
        apply_provider,
        apply_model,
        provider_factory: Some(bootstrap::build_provider_factory(
            workspace.providers.clone(),
            workspace.credentials.clone(),
            workspace.catalog.clone(),
            workspace.login.clone(),
        )),
    })
}
