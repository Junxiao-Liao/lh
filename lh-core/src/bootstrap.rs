use std::path::Path;

use crate::{
    configuration::{self, ConfigurationEditor, ConfigurationError},
    project_state::{project_config_database, sessions_directory, user_config_database},
    provider::Provider,
    session::{
        self, SessionError, SessionOwnership, entry_tree, initialize, input_admission, turn_loop,
    },
    store::{LazyDatabase, SessionDatabase, SessionId, TimestampMs, connect},
    tools::{approval, results},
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

/// The project database shared by configuration and project grants. Callers
/// clone the handle so the interactive frontend and the session runner use one
/// connection.
pub fn open_project_database(workspace_root: &Path) -> LazyDatabase {
    let mut models = toasty::ModelSet::new();
    configuration::register(&mut models);
    approval::register_project(&mut models);
    LazyDatabase::new(project_config_database(workspace_root), models)
}

/// The user-scoped configuration database under `home/.local/share/lh/`.
pub fn open_user_database(home: &Path) -> LazyDatabase {
    let mut models = toasty::ModelSet::new();
    configuration::register(&mut models);
    LazyDatabase::new(user_config_database(home), models)
}

/// The interactive frontend's configuration authority. It is the only public
/// constructor of a write-capable configuration handle.
pub async fn open_interactive_configuration(
    project_database: LazyDatabase,
    user_database: LazyDatabase,
) -> Result<ConfigurationEditor, ConfigurationError> {
    ConfigurationEditor::open(project_database, user_database).await
}

pub async fn open_runner(
    workspace_root: &Path,
    project_database: LazyDatabase,
    id: &SessionId,
    provider: Box<dyn Provider>,
    now: TimestampMs,
) -> Result<turn_loop::SessionRunner, turn_loop::TurnLoopError> {
    let sessions_directory = sessions_directory(workspace_root);
    let database_path = sessions_directory.join(format!("{}.db", id.as_str()));
    let ownership = SessionOwnership::acquire(database_path)
        .map_err(|lock_file| turn_loop::TurnLoopError::Busy { lock_file })?;
    let database = open_session(&sessions_directory, id, now)
        .await
        .map_err(turn_loop::TurnLoopError::Session)?;
    Ok(turn_loop::SessionRunner::new(
        workspace_root,
        database,
        ownership,
        provider,
        project_database,
    ))
}

fn session_models() -> toasty::ModelSet {
    let mut set = toasty::ModelSet::new();
    session::register(&mut set);
    entry_tree::register(&mut set);
    input_admission::register(&mut set);
    turn_loop::register(&mut set);
    results::register(&mut set);
    approval::register_session(&mut set);
    approval::register_decisions(&mut set);
    set
}
