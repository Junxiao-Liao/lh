use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use agent_client_protocol::{Error, Result};
use lh_core::api::{
    extensions::FailClosedTrust,
    session::{EventSink, SessionListing, TurnLoopError},
    storage::SessionId,
};
use lh_core::bootstrap;
use tokio::sync::{Mutex, Notify, RwLock, mpsc};

use crate::{
    engine::now_ms, ext::ensure_auto_installed, paths,
    startup::ignored_settings::ignored_settings_notice, storage_cleanup::spawn_storage_cleanup,
};

use super::{
    config::build_session_control_parts,
    session::{AcpSession, TurnQueueState},
    session_not_found_error,
    session_settings::{SessionSettings, SettingChanges},
};
use crate::acp::{
    domain::{DomainUpdate, NoticeSeverityIr},
    elicitation::{AcpAsker, OwnedQuestionRequest},
    permissions::{AcpAnswerer, OwnedPermissionRequest},
    projection::DomainEventSink,
    strings,
};

pub(crate) struct AcpHost {
    state: Mutex<HostState>,
}

struct HostState {
    workspaces: HashMap<PathBuf, Arc<WorkspaceContext>>,
    sessions: HashMap<String, Arc<AcpSession>>,
    settings: HashMap<(PathBuf, String), SessionSettings>,
}

pub(crate) struct WorkspaceContext {
    pub root: PathBuf,
    pub home: PathBuf,
    pub runtime: RwLock<bootstrap::WorkspaceRuntime>,
    session_opened: AtomicBool,
}

impl WorkspaceContext {
    fn after_first_session(
        &self,
        runtime: &bootstrap::WorkspaceRuntime,
        updates: &mpsc::UnboundedSender<DomainUpdate>,
    ) {
        if self.session_opened.swap(true, Ordering::Relaxed) {
            return;
        }
        let configuration = runtime.configuration().configuration();
        spawn_storage_cleanup(&self.root, &self.home, configuration);
        if let Some(message) = ignored_settings_notice(configuration) {
            let _ = updates.send(DomainUpdate::Notice {
                severity: NoticeSeverityIr::Warning,
                message,
            });
        }
    }
}

pub(crate) struct OpenedSession {
    pub session: Arc<AcpSession>,
    pub permissions: mpsc::UnboundedReceiver<OwnedPermissionRequest>,
    pub questions: mpsc::UnboundedReceiver<OwnedQuestionRequest>,
    pub updates: mpsc::UnboundedReceiver<DomainUpdate>,
}

struct OpenSessionRequest {
    workspace: Arc<WorkspaceContext>,
    cwd: PathBuf,
    session_id: SessionId,
    elicitation_supported: bool,
    session_model: Option<String>,
    changes: SettingChanges,
}

impl AcpHost {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(HostState {
                workspaces: HashMap::new(),
                sessions: HashMap::new(),
                settings: HashMap::new(),
            }),
        }
    }

    pub(crate) async fn workspace_for(&self, cwd: &Path) -> Result<Arc<WorkspaceContext>> {
        if !cwd.is_absolute() {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_CWD_ABSOLUTE).to_string()));
        }
        let root = lh_core::api::project_state::resolve_workspace_root(cwd)
            .map_err(|error| Error::invalid_params().data(error.to_string()))?;
        if !root.is_dir() {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_WORKSPACE_MISSING).to_string()));
        }
        lh_core::api::project_state::ensure_state_tree(&root)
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

    pub(crate) async fn list_sessions(&self, cwd: Option<&Path>) -> Result<Vec<SessionListing>> {
        let dir = match cwd {
            Some(path) => {
                if !path.is_absolute() {
                    return Err(Error::invalid_params()
                        .data(rust_i18n::t!(strings::ERROR_CWD_ABSOLUTE).to_string()));
                }
                lh_core::api::project_state::resolve_workspace_root(path)
                    .map_err(|error| Error::invalid_params().data(error.to_string()))?
            }
            None => {
                let current = std::env::current_dir()
                    .map_err(|error| Error::internal_error().data(error.to_string()))?;
                lh_core::api::project_state::resolve_workspace_root(&current)
                    .map_err(|error| Error::invalid_params().data(error.to_string()))?
            }
        };
        if !lh_core::api::project_state::sessions_directory(&dir).is_dir() {
            return Ok(Vec::new());
        }
        Ok(bootstrap::list_sessions(&dir).await)
    }

    pub(crate) async fn create_session(
        &self,
        cwd: &Path,
        elicitation_supported: bool,
        changes: SettingChanges,
    ) -> Result<OpenedSession> {
        let workspace = self.workspace_for(cwd).await?;
        let raw_id = format!("s-{}-{}", now_ms().0, uuid::Uuid::new_v4().simple());
        let session_id = SessionId::new(&raw_id)
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        Box::pin(self.open_session_internal(OpenSessionRequest {
            workspace,
            cwd: cwd.to_path_buf(),
            session_id,
            elicitation_supported,
            session_model: None,
            changes,
        }))
        .await
    }

    pub(crate) async fn attach_existing_session(
        &self,
        raw_id: &str,
        cwd: &Path,
        elicitation_supported: bool,
        changes: SettingChanges,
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
        let meta = read_existing_metadata(&workspace.root, &session_id, raw_id).await?;
        if meta.parent.is_some() {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_CHILD_ATTACH, id = raw_id).to_string()));
        }
        let session_model = meta.model.filter(|model| !model.trim().is_empty());
        Box::pin(self.open_session_internal(OpenSessionRequest {
            workspace,
            cwd: cwd.to_path_buf(),
            session_id,
            elicitation_supported,
            session_model,
            changes,
        }))
        .await
    }

    pub(crate) async fn fork_session(
        &self,
        raw_id: &str,
        cwd: &Path,
        elicitation_supported: bool,
        changes: SettingChanges,
    ) -> Result<OpenedSession> {
        let source_id = SessionId::new(raw_id)
            .map_err(|error| Error::invalid_params().data(error.to_string()))?;
        let workspace = self.workspace_for(cwd).await?;
        let meta = read_existing_metadata(&workspace.root, &source_id, raw_id).await?;
        if meta.parent.is_some() {
            return Err(Error::invalid_params()
                .data(rust_i18n::t!(strings::ERROR_CHILD_FORK, id = raw_id).to_string()));
        }
        let inherited = self
            .settings_of(&(workspace.root.clone(), raw_id.to_owned()))
            .await;
        let session_model = meta.model.filter(|model| !model.trim().is_empty());
        let fork_id = bootstrap::fork_session(&workspace.root, &source_id, now_ms())
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        Box::pin(self.open_session_internal(OpenSessionRequest {
            workspace,
            cwd: cwd.to_path_buf(),
            session_id: fork_id,
            elicitation_supported,
            session_model,
            changes: changes.applied_to(inherited).into(),
        }))
        .await
    }

    async fn settings_of(&self, key: &(PathBuf, String)) -> SessionSettings {
        let guard = self.state.lock().await;
        guard.settings.get(key).cloned().unwrap_or_default()
    }

    async fn open_session_internal(&self, request: OpenSessionRequest) -> Result<OpenedSession> {
        let settings_key = (
            request.workspace.root.clone(),
            request.session_id.as_str().to_owned(),
        );
        let settings = request
            .changes
            .applied_to(self.settings_of(&settings_key).await);
        let (perm_tx, perm_rx) = mpsc::unbounded_channel();
        let (quest_tx, quest_rx) = mpsc::unbounded_channel();
        let (updates_tx, updates_rx) = mpsc::unbounded_channel();
        let closed = Arc::new(AtomicBool::new(false));
        let answerer = Arc::new(AcpAnswerer::new(perm_tx, Arc::clone(&closed)));
        let asker = Arc::new(AcpAsker::new(
            request.elicitation_supported,
            quest_tx,
            Arc::clone(&closed),
        ));
        let event_sink: Arc<dyn EventSink> = Arc::new(DomainEventSink::new(updates_tx.clone()));

        let (runner, reviewer, reviewer_follows_main) = {
            let runtime = request.workspace.runtime.read().await;
            let mut parts = build_session_control_parts(
                &runtime,
                Some(request.cwd.clone()),
                answerer,
                asker,
                event_sink,
                request.session_model.as_deref(),
            );
            parts.capabilities.native_delegation = settings.native_delegation;
            let runner =
                Box::pin(runtime.open_runner(&request.session_id, parts.capabilities, now_ms()))
                    .await
                    .map(|runner| {
                        runner.with_extra_system_sections(settings.system_sections.clone())
                    })
                    .map_err(|error| map_open_runner_error(error, request.session_id.as_str()))?;
            request.workspace.after_first_session(&runtime, &updates_tx);
            (runner, parts.reviewer, parts.reviewer_follows_main)
        };

        let session = Arc::new(AcpSession {
            id: request.session_id.as_str().to_owned(),
            workspace: request.workspace,
            cwd: request.cwd,
            runner: Arc::new(runner),
            reviewer,
            reviewer_follows_main,
            native_delegation: settings.native_delegation,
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
        guard.settings.insert(settings_key, settings);
        Ok(OpenedSession {
            session,
            permissions: perm_rx,
            questions: quest_rx,
            updates: updates_rx,
        })
    }

    pub(crate) async fn get_session(&self, id: &str) -> Result<Arc<AcpSession>> {
        let guard = self.state.lock().await;
        guard
            .sessions
            .get(id)
            .cloned()
            .ok_or_else(|| session_not_found_error(id))
    }

    pub(crate) async fn close_session(&self, id: &str) -> Result<bool> {
        let removed = {
            let mut guard = self.state.lock().await;
            guard.sessions.remove(id)
        };
        let existed = removed.is_some();
        if let Some(session) = removed {
            let workspace_root = session.workspace.root.clone();
            let shutdown: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> =
                Box::pin(session.fail_closed_shutdown());
            shutdown.await;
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

    pub(crate) async fn logout_all(&self) -> Result<()> {
        let home = paths::home();
        let auth = bootstrap::open_auth_database(&home);
        let credentials = bootstrap::open_credential_store(auth);
        credentials
            .forget_model_providers()
            .await
            .map_err(|error| Error::internal_error().data(error.to_string()))?;
        Ok(())
    }

    pub(crate) async fn shutdown_all(&self) {
        let (sessions, workspaces): (Vec<Arc<AcpSession>>, Vec<Arc<WorkspaceContext>>) = {
            let mut guard = self.state.lock().await;
            let sessions = guard.sessions.drain().map(|(_, s)| s).collect();
            let workspaces = guard.workspaces.drain().map(|(_, w)| w).collect();
            (sessions, workspaces)
        };
        for session in sessions {
            let shutdown: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> =
                Box::pin(session.fail_closed_shutdown());
            shutdown.await;
        }
        for workspace in workspaces {
            workspace.runtime.read().await.close_extensions().await;
        }
    }
}

async fn read_existing_metadata(
    workspace_root: &Path,
    session_id: &SessionId,
    raw_id: &str,
) -> Result<lh_core::api::session::SessionMetadata> {
    let existing = bootstrap::open_read_only_existing_session(workspace_root, session_id)
        .await
        .map_err(|error| Error::internal_error().data(error.to_string()))?;
    let Some(ro) = existing else {
        return Err(session_not_found_error(raw_id));
    };
    let meta = ro
        .metadata()
        .await
        .map_err(|error| Error::internal_error().data(error.to_string()))?;
    Ok(meta)
}

fn map_open_runner_error(error: TurnLoopError, session_id: &str) -> Error {
    match error {
        TurnLoopError::Busy { .. } => Error::invalid_params()
            .data(rust_i18n::t!(strings::ERROR_SESSION_ALREADY_OPEN, id = session_id).to_string()),
        other @ TurnLoopError::SessionLockedByAnotherProcess { .. } => {
            Error::invalid_params().data(other.to_string())
        }
        other => Error::internal_error().data(other.to_string()),
    }
}

async fn open_workspace_context(root: PathBuf) -> Result<WorkspaceContext> {
    let home = paths::home();
    let home_for_sync = home.clone();
    let _ = tokio::task::spawn_blocking(move || ensure_auto_installed(&home_for_sync)).await;
    let runtime = bootstrap::WorkspaceRuntime::open(bootstrap::WorkspaceRuntimeConfig {
        workspace_root: root.clone(),
        home: home.clone(),
        explicit_extensions: &[],
        frontend_keys: crate::startup::frontend_config_keys(),
        trust: &FailClosedTrust,
        interrupt: Arc::new(AtomicBool::new(false)),
        now: now_ms(),
    })
    .await
    .map_err(|error| Error::internal_error().data(error.to_string()))?;
    Ok(WorkspaceContext {
        root,
        home,
        runtime: RwLock::new(runtime),
        session_opened: AtomicBool::new(false),
    })
}
