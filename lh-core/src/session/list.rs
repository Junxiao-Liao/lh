use std::{fs, path::Path};

use super::listing::SessionListing;
use crate::{
    entry_tree::{EntryTree, register},
    session::Session,
    store::{SessionDatabase, SessionId, connect},
};

/// Lists the sessions in a sessions directory, newest first. Each database is
/// opened briefly for its metadata and first-message preview, then closed; a
/// file that is not a readable session database is skipped. No file is created
/// and no full history is loaded.
pub async fn list_sessions(sessions_directory: &Path) -> Vec<SessionListing> {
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
        if let Some(listing) = read_listing(&path, id).await {
            listings.push(listing);
        }
    }
    listings.sort_by_key(|listing| std::cmp::Reverse(listing.updated_at));
    listings
}

async fn read_listing(path: &Path, id: SessionId) -> Option<SessionListing> {
    let mut models = toasty::ModelSet::new();
    crate::session::register(&mut models);
    register(&mut models);
    let database = connect(path, models).await.ok()?;
    let database = SessionDatabase::new(database, path.to_path_buf(), id);
    let metadata = Session::new(&database).metadata().await.ok()?;
    if metadata.parent.is_some() {
        return None;
    }
    let first_message = EntryTree::new(&database)
        .first_user_text()
        .await
        .ok()
        .flatten();
    Some(SessionListing {
        id: metadata.id,
        title: metadata.title,
        created_at: metadata.created_at,
        updated_at: metadata.updated_at,
        first_message,
    })
}