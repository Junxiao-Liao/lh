use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, Weak, atomic::AtomicBool},
};

use crate::{
    extensions, mcp,
    project_state::{database_sidecars, database_use_lock, sessions_directory},
    provider::CredentialStore,
    session::{
        self, ReadOnlySession, SessionError, SessionOwnership, SessionOwnershipError,
        copy_open_session, initialize, turn_loop,
    },
    store::{
        DatabaseError, LockFile, SessionDatabase, SessionDatabaseShared, SessionId, TimestampMs,
        connect, connect_for_reading,
    },
    tools::{ToolPolicy, approval},
};

use super::{
    registry::session_models,
    workspace_runtime::{
        ProjectDatabase, WorkspaceRuntime, open_auth_database, open_credential_store,
        open_user_database,
    },
};

pub async fn open_shared_session_database(
    path: &Path,
    id: &SessionId,
) -> Result<SessionDatabase, DatabaseError> {
    let slot = shared_session_database(path);
    let mut open_database = slot.lock().await;
    if let Some(shared) = open_database.upgrade() {
        return Ok(SessionDatabase::new(shared, path.to_path_buf(), id.clone()));
    }
    let db = connect(path, session_models()).await?;
    let shared = Arc::new(SessionDatabaseShared::new(db));
    *open_database = Arc::downgrade(&shared);
    Ok(SessionDatabase::new(shared, path.to_path_buf(), id.clone()))
}

async fn open_session_database_for_reading(
    path: &Path,
    id: &SessionId,
) -> Result<SessionDatabase, DatabaseError> {
    let slot = shared_session_database(path);
    let mut open_database = slot.lock().await;
    let shared = match open_database.upgrade() {
        Some(shared) => shared,
        None => Arc::new(connect_for_reading(path, session_models()).await?.into()),
    };
    if !shared.is_copy() {
        *open_database = Arc::downgrade(&shared);
    }
    Ok(SessionDatabase::new(shared, path.to_path_buf(), id.clone()))
}

type SharedDatabaseSlot = Arc<tokio::sync::Mutex<Weak<SessionDatabaseShared>>>;

fn shared_session_database(path: &Path) -> SharedDatabaseSlot {
    static REGISTRY: OnceLock<Mutex<HashMap<PathBuf, SharedDatabaseSlot>>> = OnceLock::new();
    let key = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut registry = REGISTRY
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Arc::clone(registry.entry(key).or_default())
}

pub async fn open_session(
    sessions_directory: &Path,
    id: &SessionId,
    now: TimestampMs,
) -> Result<SessionDatabase, SessionError> {
    let path = sessions_directory.join(format!("{}.db", id.as_str()));
    let database = open_shared_session_database(&path, id)
        .await
        .map_err(SessionError::Database)?;
    let mut db = database.db();
    initialize(&mut db, &path, id, now).await?;
    Ok(database)
}

pub fn session_exists(workspace_root: &Path, id: &SessionId) -> bool {
    sessions_directory(workspace_root)
        .join(format!("{}.db", id.as_str()))
        .is_file()
}

pub async fn wait_session_ownership_released(workspace_root: &Path, id: &SessionId) {
    let path = sessions_directory(workspace_root).join(format!("{}.db", id.as_str()));
    session::wait_released(path).await;
}

pub async fn fork_session(
    workspace_root: &Path,
    source_id: &SessionId,
    now: TimestampMs,
) -> Result<SessionId, turn_loop::TurnLoopError> {
    let target_id = SessionId::trusted(format!("s-{}-{}", now.0, uuid::Uuid::new_v4().simple()));
    let sessions_dir = sessions_directory(workspace_root);
    let target_path = sessions_dir.join(format!("{}.db", target_id.as_str()));
    let source_path = sessions_dir.join(format!("{}.db", source_id.as_str()));
    let _source_use = LockFile::try_acquire(database_use_lock(&source_path));
    let result = async {
        let source = open_session_database_for_reading(&source_path, source_id)
            .await
            .map_err(|error| turn_loop::TurnLoopError::Session(SessionError::Database(error)))?;
        initialize(&mut source.db(), &source_path, source_id, now)
            .await
            .map_err(turn_loop::TurnLoopError::Session)?;
        let target = open_session(&sessions_dir, &target_id, now)
            .await
            .map_err(turn_loop::TurnLoopError::Session)?;
        copy_open_session(&source, &target, now).await
    }
    .await;
    if result.is_err() {
        remove_session_files(&target_path);
    }
    result.map(|()| target_id)
}

fn remove_session_files(path: &Path) {
    for file in database_sidecars(path)
        .into_iter()
        .chain([path.to_path_buf()])
    {
        let _ = fs::remove_file(file);
    }
}

pub async fn open_read_only_existing_session(
    workspace_root: &Path,
    id: &SessionId,
) -> Result<Option<ReadOnlySession>, SessionError> {
    if !session_exists(workspace_root, id) {
        return Ok(None);
    }
    let session = open_read_only_session(&sessions_directory(workspace_root), id).await?;
    Ok(Some(session))
}

pub async fn open_read_only_session(
    sessions_directory: &Path,
    id: &SessionId,
) -> Result<ReadOnlySession, SessionError> {
    let path = sessions_directory.join(format!("{}.db", id.as_str()));
    let database = open_session_database_for_reading(&path, id)
        .await
        .map_err(SessionError::Database)?;
    Ok(ReadOnlySession::new(database))
}

pub async fn list_sessions(workspace_root: &Path) -> Vec<session::SessionListing> {
    Box::pin(session::list_sessions(
        &sessions_directory(workspace_root),
        |path, id| async move { open_session_database_for_reading(&path, &id).await },
    ))
    .await
}

pub async fn open_runner(
    workspace_root: &Path,
    project: ProjectDatabase,
    id: &SessionId,
    capabilities: turn_loop::SessionCapabilities,
    now: TimestampMs,
) -> Result<turn_loop::SessionRunner, turn_loop::TurnLoopError> {
    Box::pin(open_runner_with_policy(
        workspace_root,
        project,
        id,
        capabilities,
        ToolPolicy::Normal,
        now,
    ))
    .await
}

pub async fn open_headless_runner(
    workspace_root: &Path,
    project: ProjectDatabase,
    id: &SessionId,
    capabilities: turn_loop::SessionCapabilities,
    allow_mutations: bool,
    now: TimestampMs,
) -> Result<turn_loop::SessionRunner, turn_loop::TurnLoopError> {
    Box::pin(open_runner_with_policy(
        workspace_root,
        project,
        id,
        capabilities,
        ToolPolicy::Headless { allow_mutations },
        now,
    ))
    .await
}

pub(super) async fn open_runner_from_runtime(
    runtime: &WorkspaceRuntime,
    id: &SessionId,
    capabilities: turn_loop::SessionCapabilities,
    policy: ToolPolicy,
    now: TimestampMs,
) -> Result<turn_loop::SessionRunner, turn_loop::TurnLoopError> {
    let workspace_root = runtime.workspace_root();
    let sessions_dir = sessions_directory(workspace_root);
    let database_path = sessions_dir.join(format!("{}.db", id.as_str()));
    let ownership = SessionOwnership::acquire(database_path).map_err(map_ownership_error)?;
    let database = open_session(&sessions_dir, id, now)
        .await
        .map_err(turn_loop::TurnLoopError::Session)?;
    let interrupt = Arc::new(AtomicBool::new(false));
    let mcp_manager = Arc::clone(runtime.mcp_manager());
    let mcp_active = has_usable_mcp_servers(runtime.extensions(), &mcp_manager).await;
    Box::pin(assemble_and_reconcile(AssembleRunnerRequest {
        workspace_root,
        sessions_dir: &sessions_dir,
        database,
        ownership,
        capabilities,
        project_grants: runtime.project_grants().clone(),
        extensions: Arc::new(runtime.extensions().for_new_session()),
        owns_mcp_manager: false,
        extension_credentials: Some(runtime.credentials().clone()),
        mcp_manager: Some(mcp_manager),
        mcp_active,
        interrupt,
        policy,
        now,
    }))
    .await
}

async fn open_runner_with_policy(
    workspace_root: &Path,
    project: ProjectDatabase,
    id: &SessionId,
    capabilities: turn_loop::SessionCapabilities,
    policy: ToolPolicy,
    now: TimestampMs,
) -> Result<turn_loop::SessionRunner, turn_loop::TurnLoopError> {
    let sessions_dir = sessions_directory(workspace_root);
    let database_path = sessions_dir.join(format!("{}.db", id.as_str()));
    let ownership = SessionOwnership::acquire(database_path).map_err(map_ownership_error)?;
    let database = open_session(&sessions_dir, id, now)
        .await
        .map_err(turn_loop::TurnLoopError::Session)?;
    let interrupt = Arc::new(AtomicBool::new(false));
    let (extensions, owns_mcp_manager, extension_credentials, mcp_manager) =
        match &capabilities.extensions {
            Some(request) => {
                let user = open_user_database(&request.home);
                let mut loaded = extensions::load(extensions::LoadRequest {
                    workspace_root,
                    home: &request.home,
                    explicit: &request.explicit_paths,
                    project_database: project.database.clone(),
                    user_database: user.database.clone(),
                    trust: request.trust.as_ref(),
                    interrupt: Arc::clone(&interrupt),
                    now,
                })
                .await;
                extensions::remove_tools_disabled_by_config(
                    &mut loaded,
                    &capabilities.configuration.get(),
                );
                let credentials = open_credential_store(open_auth_database(&request.home));
                let mcp_store = mcp::McpServerStore::new(project.database.clone(), user.database);
                let trust_store = extensions::manifest::TrustStore::new(project.database.clone());
                let manager = Arc::new(mcp::McpClientManager::new(
                    workspace_root.to_path_buf(),
                    request.home.clone(),
                    mcp_store,
                    credentials.clone(),
                    trust_store,
                ));
                (Arc::new(loaded), true, Some(credentials), Some(manager))
            }
            None => (
                Arc::new(extensions::LoadedExtensions {
                    extensions: Vec::new(),
                    errors: Arc::default(),
                }),
                false,
                None,
                None,
            ),
        };
    let mcp_active = match &mcp_manager {
        Some(manager) => has_usable_mcp_servers(&extensions, manager).await,
        None => false,
    };
    Box::pin(assemble_and_reconcile(AssembleRunnerRequest {
        workspace_root,
        sessions_dir: &sessions_dir,
        database,
        ownership,
        capabilities,
        project_grants: approval::ProjectGrantStore::new(project.database),
        extensions,
        owns_mcp_manager,
        extension_credentials,
        mcp_manager,
        mcp_active,
        interrupt,
        policy,
        now,
    }))
    .await
}

fn map_ownership_error(error: SessionOwnershipError) -> turn_loop::TurnLoopError {
    match error {
        SessionOwnershipError::InProcess { lock_file } => {
            turn_loop::TurnLoopError::Busy { lock_file }
        }
        SessionOwnershipError::AnotherProcess { lock_file } => {
            turn_loop::TurnLoopError::SessionLockedByAnotherProcess { lock_file }
        }
        SessionOwnershipError::Io { lock_file, source } => {
            turn_loop::TurnLoopError::SessionLockIo { lock_file, source }
        }
    }
}

async fn has_usable_mcp_servers(
    extensions: &extensions::LoadedExtensions,
    manager: &mcp::McpClientManager,
) -> bool {
    let extension_enabled = extensions
        .extensions
        .iter()
        .any(|ext| ext.name == "mcp" && ext.enabled);
    extension_enabled && manager.has_enabled_servers().await
}

struct AssembleRunnerRequest<'a> {
    workspace_root: &'a Path,
    sessions_dir: &'a Path,
    database: SessionDatabase,
    ownership: Arc<SessionOwnership>,
    capabilities: turn_loop::SessionCapabilities,
    project_grants: approval::ProjectGrantStore,
    extensions: Arc<extensions::LoadedExtensions>,
    owns_mcp_manager: bool,
    extension_credentials: Option<CredentialStore>,
    mcp_manager: Option<Arc<mcp::McpClientManager>>,
    mcp_active: bool,
    interrupt: Arc<AtomicBool>,
    policy: ToolPolicy,
    now: TimestampMs,
}

async fn assemble_and_reconcile(
    request: AssembleRunnerRequest<'_>,
) -> Result<turn_loop::SessionRunner, turn_loop::TurnLoopError> {
    let AssembleRunnerRequest {
        workspace_root,
        sessions_dir,
        database,
        ownership,
        capabilities,
        project_grants,
        extensions,
        owns_mcp_manager,
        extension_credentials,
        mcp_manager,
        mcp_active,
        interrupt,
        policy,
        now,
    } = request;
    let child_openers = turn_loop::ChildDatabaseOpeners {
        open_writable: {
            let sessions_dir = sessions_dir.to_path_buf();
            Arc::new(move |id, now| {
                let sessions_dir = sessions_dir.clone();
                Box::pin(async move { open_session(&sessions_dir, &id, now).await })
            })
        },
        open_read_only: {
            let sessions_dir = sessions_dir.to_path_buf();
            Arc::new(move |id| {
                let sessions_dir = sessions_dir.clone();
                Box::pin(async move {
                    let path = sessions_dir.join(format!("{}.db", id.as_str()));
                    if !path.is_file() {
                        return Ok(None);
                    }
                    open_session_database_for_reading(&path, &id)
                        .await
                        .map(Some)
                        .map_err(SessionError::Database)
                })
            })
        },
    };
    let assemble_request = turn_loop::SessionAssembleRequest {
        workspace_root: workspace_root.to_path_buf(),
        database,
        ownership,
        capabilities,
        project_grants,
        extensions,
        owns_mcp_manager,
        extension_credentials,
        mcp_manager: mcp_manager.clone(),
        interrupt_signal: Arc::new(turn_loop::InterruptSignal::new(interrupt)),
        child_openers: Some(child_openers),
    };
    let mut engine = match policy {
        ToolPolicy::Headless { allow_mutations } => {
            turn_loop::SessionEngine::assemble_headless(assemble_request, allow_mutations)
        }
        _ => turn_loop::SessionEngine::assemble(assemble_request),
    };
    engine.attach_mcp(mcp_manager, mcp_active);
    let runner = turn_loop::SessionRunner::new(engine);
    runner.reconcile_background_tasks(now).await?;
    runner.reconcile_children(now).await?;
    runner.reconcile_dynamic_workflows(now).await?;
    runner.pause_goal(now).await?;
    Ok(runner)
}
