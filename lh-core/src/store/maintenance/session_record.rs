use std::path::Path;

use toasty::stmt::Value;

use crate::store::connect_existing_raw;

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
    let Some(mut db) = connect_existing_raw(db_path).await else {
        return from_file_times;
    };
    let details_changed = first_column(&mut db, "SELECT updated_at_ms FROM session_metadata").await;
    let last_messages = first_column(&mut db, "SELECT updated_at_ms FROM transcript_branch").await;
    let last_used_ms = details_changed
        .zip(last_messages)
        .and_then(|(details, messages)| details.iter().chain(&messages).filter_map(integer).max())
        .unwrap_or(from_file_times.last_used_ms);
    let parent_id = first_column(&mut db, "SELECT parent_session_id FROM session_metadata")
        .await
        .into_iter()
        .flatten()
        .find_map(text);
    let child_ids = first_column(&mut db, "SELECT child_id FROM child_run")
        .await
        .into_iter()
        .flatten()
        .filter_map(text)
        .collect();
    SessionRecord {
        last_used_ms,
        parent_id,
        child_ids,
    }
}

async fn first_column(db: &mut toasty::Db, query: &str) -> Option<Vec<Value>> {
    let rows = toasty::sql::query(query).exec(db).await.ok()?;
    Some(
        rows.iter()
            .filter_map(|row| row.as_record())
            .filter_map(|record| record.fields.first().cloned())
            .collect(),
    )
}

fn integer(value: &Value) -> Option<i64> {
    match value {
        Value::I64(number) => Some(*number),
        _ => None,
    }
}

fn text(value: Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text),
        _ => None,
    }
}
