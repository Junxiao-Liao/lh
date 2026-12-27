use std::path::Path;

use rusqlite::{Connection, types::FromSql};

use crate::store::with_existing_database;

use super::inspect::database_modified_ms;

#[derive(Clone, Debug)]
pub(super) struct SessionRecord {
    pub(super) last_used_ms: i64,
    pub(super) parent_id: Option<String>,
    pub(super) child_ids: Vec<String>,
}

impl SessionRecord {
    pub(super) fn from_file_times(db_path: &Path) -> Self {
        Self {
            last_used_ms: database_modified_ms(db_path),
            parent_id: None,
            child_ids: Vec::new(),
        }
    }
}

pub(super) async fn read_session_record(db_path: &Path) -> SessionRecord {
    let from_file_times = SessionRecord::from_file_times(db_path);
    let changed_at_ms = from_file_times.last_used_ms;
    with_existing_database(db_path, move |database| {
        Ok(record_from(database, changed_at_ms))
    })
    .await
    .unwrap_or(from_file_times)
}

fn record_from(database: &Connection, changed_at_ms: i64) -> SessionRecord {
    let details_changed = first_column(database, "SELECT updated_at_ms FROM session_metadata");
    let last_messages = first_column(database, "SELECT updated_at_ms FROM transcript_branch");
    let last_used_ms = details_changed
        .and_then(|details| Ok(details.into_iter().chain(last_messages?).max()))
        .ok()
        .flatten()
        .unwrap_or(changed_at_ms);
    let parent_ids: Vec<Option<String>> =
        first_column(database, "SELECT parent_session_id FROM session_metadata")
            .unwrap_or_default();
    SessionRecord {
        last_used_ms,
        parent_id: parent_ids.into_iter().flatten().next(),
        child_ids: first_column(database, "SELECT child_id FROM child_run").unwrap_or_default(),
    }
}

fn first_column<Value: FromSql>(
    database: &Connection,
    query: &str,
) -> rusqlite::Result<Vec<Value>> {
    database
        .prepare(query)?
        .query_map((), |row| row.get(0))?
        .collect()
}
