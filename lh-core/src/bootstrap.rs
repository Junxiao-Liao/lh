use std::path::Path;

use crate::{
    project_state::sessions_directory,
    provider::Provider,
    session::{
        self, SessionError, SessionOwnership, entry_tree, initialize, input_admission, turn_loop,
    },
    store::{SessionDatabase, SessionId, TimestampMs, connect},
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

pub async fn open_runner(
    workspace_root: &Path,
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
