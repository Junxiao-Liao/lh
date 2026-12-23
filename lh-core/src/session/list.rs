use std::{
    fs,
    future::Future,
    path::{Path, PathBuf},
};

use super::listing::SessionListing;
use crate::{
    entry_tree::EntryTree,
    session::Session,
    store::{DatabaseError, SessionDatabase, SessionId},
};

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
    let database = open_database(path.to_path_buf(), id).await.ok()?;
    let metadata = Session::new(&database).metadata().await.ok()?;
    if metadata.parent.is_some() {
        return None;
    }
    let entry_tree = EntryTree::new(&database);
    let first_message = entry_tree.first_user_text().await.ok().flatten();
    let message_count = entry_tree.entry_count().await.unwrap_or(0);
    Some(SessionListing {
        id: metadata.id,
        title: metadata.title,
        created_at: metadata.created_at,
        updated_at: metadata.updated_at,
        first_message,
        message_count,
    })
}
