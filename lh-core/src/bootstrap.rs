use std::path::Path;

use crate::{
    configuration::{self, ConfigurationEditor, ConfigurationError, KeyEntry},
    project_state::{project_config_database, sessions_directory, user_config_database},
    provider::Provider,
    session::{
        self, SessionError, SessionOwnership, entry_tree, initialize, input_admission, turn_loop,
    },
    store::{LazyDatabase, SessionDatabase, SessionId, TimestampMs, connect},
    tools::{approval, results},
};

/// The project database opened once: configuration and project grants share
/// this one connection. The token is opaque — only bootstrap functions accept
/// it, so no caller holds a raw connection.
#[derive(Clone)]
pub struct ProjectDatabase {
    database: LazyDatabase,
}

/// The user-scoped configuration database under `home/.local/share/lh/`.
#[derive(Clone)]
pub struct UserDatabase {
    database: LazyDatabase,
}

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

pub fn open_project_database(workspace_root: &Path) -> ProjectDatabase {
    let mut models = toasty::ModelSet::new();
    configuration::register(&mut models);
    approval::register_project(&mut models);
    ProjectDatabase {
        database: LazyDatabase::new(project_config_database(workspace_root), models),
    }
}

pub fn open_user_database(home: &Path) -> UserDatabase {
    let mut models = toasty::ModelSet::new();
    configuration::register(&mut models);
    UserDatabase {
        database: LazyDatabase::new(user_config_database(home), models),
    }
}

/// The interactive frontend's configuration authority. It is the only public
/// constructor of a write-capable configuration handle.
pub async fn open_interactive_configuration(
    project: ProjectDatabase,
    user: UserDatabase,
) -> Result<ConfigurationEditor, ConfigurationError> {
    ConfigurationEditor::open(project.database, user.database, configuration_keys()).await
}

/// The typed project-grant store over the shared project connection.
pub fn open_project_grants(project: ProjectDatabase) -> approval::ProjectGrantStore {
    approval::ProjectGrantStore::new(project.database)
}

pub async fn open_runner(
    workspace_root: &Path,
    project: ProjectDatabase,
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
    Ok(turn_loop::SessionRunner::new(turn_loop::SessionDeps {
        workspace_root: workspace_root.to_path_buf(),
        session: database,
        ownership,
        provider,
        project_grants: approval::ProjectGrantStore::new(project.database),
    }))
}

fn configuration_keys() -> Vec<KeyEntry> {
    let mut keys = configuration::config_keys();
    keys.extend(approval::config_keys());
    keys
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
