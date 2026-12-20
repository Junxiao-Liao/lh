use std::{
    fs,
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

use crate::{
    extensions,
    project_state::sessions_directory,
    provider::CredentialStore,
    session::{
        self, CopyScope, ReadOnlySession, SessionError, SessionOwnership, copy_open_session,
        initialize, turn_loop,
    },
    store::{SessionDatabase, SessionId, TimestampMs, connect},
    tools::{ToolPolicy, approval},
};

use super::{
    registry::session_models,
    workspace_runtime::{
        ProjectDatabase, WorkspaceRuntime, open_auth_database, open_credential_store,
        open_project_install_store, open_trust_store, open_user_database, open_user_install_store,
    },
};

pub async fn open_session(
    sessions_directory: &Path,
    id: &SessionId,
    now: TimestampMs,
) -> Result<SessionDatabase, SessionError> {
    let path = sessions_directory.join(format!("{}.db", id.as_str()));
    let mut db = connect(&path, session_models())
        .await
        .map_err(SessionError::Database)?;
    initialize(&mut db, &path, id, now).await?;
    Ok(SessionDatabase::new(db, path, id.clone()))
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
    leaf: Option<crate::entry_tree::EntryOrdinal>,
    now: TimestampMs,
) -> Result<SessionId, turn_loop::TurnLoopError> {
    copy_session(
        workspace_root,
        source_id,
        CopyScope::ActiveBranch { leaf },
        now,
    )
    .await
}

pub async fn clone_session(
    workspace_root: &Path,
    source_id: &SessionId,
    now: TimestampMs,
) -> Result<SessionId, turn_loop::TurnLoopError> {
    copy_session(workspace_root, source_id, CopyScope::FullTree, now).await
}

async fn copy_session(
    workspace_root: &Path,
    source_id: &SessionId,
    scope: CopyScope,
    now: TimestampMs,
) -> Result<SessionId, turn_loop::TurnLoopError> {
    let target_id = SessionId::trusted(format!("s-{}-{}", now.0, uuid::Uuid::new_v4().simple()));
    let sessions_dir = sessions_directory(workspace_root);
    let target_path = sessions_dir.join(format!("{}.db", target_id.as_str()));
    let result = async {
        let source = open_session(&sessions_dir, source_id, now)
            .await
            .map_err(turn_loop::TurnLoopError::Session)?;
        let target = open_session(&sessions_dir, &target_id, now)
            .await
            .map_err(turn_loop::TurnLoopError::Session)?;
        copy_open_session(&source, &target, scope, now).await
    }
    .await;
    if result.is_err() {
        remove_session_files(&target_path);
    }
    result.map(|()| target_id)
}

fn remove_session_files(path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_os_string();
        name.push(suffix);
        let _ = fs::remove_file(Path::new(&name));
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
    let database = open_session(sessions_directory, id, TimestampMs(0)).await?;
    Ok(ReadOnlySession::new(database))
}

pub async fn list_sessions(workspace_root: &Path) -> Vec<session::SessionListing> {
    session::list_sessions(&sessions_directory(workspace_root)).await
}

pub async fn open_runner(
    workspace_root: &Path,
    project: ProjectDatabase,
    id: &SessionId,
    capabilities: turn_loop::SessionCapabilities,
    now: TimestampMs,
) -> Result<turn_loop::SessionRunner, turn_loop::TurnLoopError> {
    open_runner_with_policy(
        workspace_root,
        project,
        id,
        capabilities,
        ToolPolicy::Normal,
        now,
    )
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
    open_runner_with_policy(
        workspace_root,
        project,
        id,
        capabilities,
        ToolPolicy::Headless { allow_mutations },
        now,
    )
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
    let ownership = SessionOwnership::acquire(database_path)
        .map_err(|lock_file| turn_loop::TurnLoopError::Busy { lock_file })?;
    let database = open_session(&sessions_dir, id, now)
        .await
        .map_err(turn_loop::TurnLoopError::Session)?;
    let interrupt = Arc::new(AtomicBool::new(false));
    let manager = Arc::new(extensions::ExtensionManagerTool::new(
        workspace_root.to_path_buf(),
        runtime.home().to_path_buf(),
        open_user_install_store(runtime.user()),
        open_project_install_store(runtime.project()),
        runtime.trust_store().clone(),
    ));
    assemble_and_reconcile(
        workspace_root,
        &sessions_dir,
        database,
        ownership,
        capabilities,
        runtime.project_grants().clone(),
        Arc::clone(runtime.extensions()),
        false,
        Some(runtime.credentials().clone()),
        Some(manager),
        interrupt,
        policy,
        now,
    )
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
    let ownership = SessionOwnership::acquire(database_path)
        .map_err(|lock_file| turn_loop::TurnLoopError::Busy { lock_file })?;
    let database = open_session(&sessions_dir, id, now)
        .await
        .map_err(turn_loop::TurnLoopError::Session)?;
    let interrupt = Arc::new(AtomicBool::new(false));
    let (extensions, owns_extensions, extension_credentials, extension_manager) =
        match &capabilities.extensions {
            Some(request) => {
                let loaded = extensions::load(
                    workspace_root,
                    &request.home,
                    &request.explicit_paths,
                    project.database.clone(),
                    request.trust.as_ref(),
                    Arc::clone(&interrupt),
                    now,
                )
                .await;
                let credentials = open_credential_store(open_auth_database(&request.home));
                let user_db = open_user_database(&request.home);
                let manager = Arc::new(extensions::ExtensionManagerTool::new(
                    workspace_root.to_path_buf(),
                    request.home.clone(),
                    open_user_install_store(&user_db),
                    open_project_install_store(&project),
                    open_trust_store(project.clone()),
                ));
                (Arc::new(loaded), true, Some(credentials), Some(manager))
            }
            None => (
                Arc::new(extensions::LoadedExtensions {
                    extensions: Vec::new(),
                    errors: Vec::new(),
                }),
                false,
                None,
                None,
            ),
        };
    assemble_and_reconcile(
        workspace_root,
        &sessions_dir,
        database,
        ownership,
        capabilities,
        approval::ProjectGrantStore::new(project.database),
        extensions,
        owns_extensions,
        extension_credentials,
        extension_manager,
        interrupt,
        policy,
        now,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn assemble_and_reconcile(
    workspace_root: &Path,
    sessions_dir: &Path,
    database: SessionDatabase,
    ownership: Arc<SessionOwnership>,
    capabilities: turn_loop::SessionCapabilities,
    project_grants: approval::ProjectGrantStore,
    extensions: Arc<extensions::LoadedExtensions>,
    owns_extensions: bool,
    extension_credentials: Option<CredentialStore>,
    extension_manager: Option<Arc<extensions::ExtensionManagerTool>>,
    interrupt: Arc<AtomicBool>,
    policy: ToolPolicy,
    now: TimestampMs,
) -> Result<turn_loop::SessionRunner, turn_loop::TurnLoopError> {
    let child_opener: turn_loop::ChildDatabaseOpener = {
        let sessions_dir = sessions_dir.to_path_buf();
        Arc::new(move |id, now| {
            let sessions_dir = sessions_dir.clone();
            Box::pin(async move { open_session(&sessions_dir, &id, now).await })
        })
    };
    let engine = match policy {
        ToolPolicy::Headless { allow_mutations } => turn_loop::SessionEngine::assemble_headless(
            workspace_root.to_path_buf(),
            database,
            ownership,
            capabilities,
            project_grants,
            extensions,
            owns_extensions,
            extension_credentials,
            extension_manager,
            interrupt,
            child_opener,
            allow_mutations,
        ),
        _ => turn_loop::SessionEngine::assemble(
            workspace_root.to_path_buf(),
            database,
            ownership,
            capabilities,
            project_grants,
            extensions,
            owns_extensions,
            extension_credentials,
            extension_manager,
            interrupt,
            child_opener,
        ),
    };
    let runner = turn_loop::SessionRunner::new(engine);
    runner.reconcile_background_tasks(now).await?;
    runner.reconcile_children(now).await?;
    runner.reconcile_dynamic_workflows(now).await?;
    Ok(runner)
}
