use std::{
    fs,
    future::Future,
    path::{Path, PathBuf},
    time::Duration,
};

use tokio::time::timeout;

use super::{
    children::CHILD_ID_PREFIX,
    listing::{SessionListing, SessionProblem},
};
use crate::{
    entry_tree::{EntryTree, EntryTreeError},
    session::{Session, SessionError},
    store::{
        DatabaseError, SCHEMA_VERSION, SessionDatabase, SessionId, TimestampMs,
        database_modified_ms, read_user_version,
    },
};

const BUSY_SESSION_PATIENCE: Duration = Duration::from_secs(2);

pub(crate) async fn list_sessions<F, Fut>(
    sessions_directory: &Path,
    open_database: F,
) -> Vec<SessionListing>
where
    F: Fn(PathBuf, SessionId) -> Fut,
    Fut: Future<Output = Result<SessionDatabase, DatabaseError>>,
{
    let Ok(entries) = fs::read_dir(sessions_directory) else {
        return Vec::new();
    };
    let mut listings = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("db") {
            continue;
        }
        let Some(id) = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| SessionId::new(stem).ok())
        else {
            continue;
        };
        if let Some(listing) = read_listing(&path, id, &open_database).await {
            listings.push(listing);
        }
    }
    listings.sort_by_key(|listing| std::cmp::Reverse(listing.updated_at));
    listings
}

async fn read_listing<F, Fut>(
    path: &Path,
    id: SessionId,
    open_database: &F,
) -> Option<SessionListing>
where
    F: Fn(PathBuf, SessionId) -> Fut,
    Fut: Future<Output = Result<SessionDatabase, DatabaseError>>,
{
    let opening = open_database(path.to_path_buf(), id.clone());
    let database = match timeout(BUSY_SESSION_PATIENCE, opening).await {
        Ok(Ok(database)) => database,
        Ok(Err(error)) => return unreadable(path, id, problem_of(&error)),
        Err(_) => return unreadable(path, id, SessionProblem::Busy),
    };
    let metadata = match Session::new(&database).metadata().await {
        Ok(metadata) => metadata,
        Err(error) => {
            let problem = metadata_problem(&database, &error).await?;
            return unreadable(path, id, problem);
        }
    };
    if metadata.parent.is_some() {
        return None;
    }
    let entry_tree = EntryTree::new(&database);
    let contents = async {
        let first_message = entry_tree.first_user_text().await?;
        Ok::<_, EntryTreeError>((first_message, entry_tree.entry_count().await?))
    };
    let (first_message, message_count) = match contents.await {
        Ok(contents) => contents,
        Err(EntryTreeError::Database(error)) => return unreadable(path, id, problem_of(&error)),
        Err(_) => return unreadable(path, id, SessionProblem::Damaged),
    };
    Some(SessionListing {
        id: metadata.id,
        title: metadata.title,
        created_at: metadata.created_at,
        updated_at: metadata.updated_at,
        first_message,
        message_count,
        problem: None,
    })
}

async fn metadata_problem(
    database: &SessionDatabase,
    error: &SessionError,
) -> Option<SessionProblem> {
    if let SessionError::Database(source) = error
        && source.may_pass()
    {
        return Some(SessionProblem::Busy);
    }
    let version = read_user_version(&mut database.db(), database.path(), "").await;
    match version {
        Ok(0) => None,
        Ok(version) if version > SCHEMA_VERSION => Some(SessionProblem::MadeByNewerVersion),
        Ok(_) | Err(_) => Some(SessionProblem::Damaged),
    }
}

fn problem_of(error: &DatabaseError) -> SessionProblem {
    if error.may_pass() {
        SessionProblem::Busy
    } else {
        SessionProblem::Damaged
    }
}

fn unreadable(path: &Path, id: SessionId, problem: SessionProblem) -> Option<SessionListing> {
    let changed_at = TimestampMs(database_modified_ms(path));
    (!id.as_str().starts_with(CHILD_ID_PREFIX)).then_some(SessionListing {
        id,
        title: None,
        created_at: changed_at,
        updated_at: changed_at,
        first_message: None,
        message_count: 0,
        problem: Some(problem),
    })
}
