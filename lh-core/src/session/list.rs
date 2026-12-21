use std::{fs, path::Path};

use super::listing::SessionListing;
use crate::{entry_tree::EntryTree, session::Session, store::SessionId};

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
    let database = crate::bootstrap::open_shared_session_database(path, &id)
        .await
        .ok()?;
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
