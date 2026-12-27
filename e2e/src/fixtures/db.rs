use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
    time::{Duration, Instant},
};

use rusqlite::config::DbConfig;

use super::{config::SessionSnapshot, workspace::TestFixture};

const BUSY_DATABASE_PATIENCE: Duration = Duration::from_secs(10);

pub fn wait_for_new_session_id(fixture: &TestFixture, before: &BTreeSet<String>) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let now = fixture.session_ids();
        let mut new = now.difference(before);
        if let Some(id) = new.next() {
            assert!(new.next().is_none(), "multiple new session ids: {now:?}");
            return id.clone();
        }
        assert!(
            Instant::now() < deadline,
            "new session database never appeared; before={before:?} now={now:?}"
        );
        std::thread::sleep(Duration::from_millis(40));
    }
}

pub fn wait_for_child_session_id(fixture: &TestFixture) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        for id in fixture.session_ids() {
            if let Ok(snapshot) = fixture.try_snapshot_session(&id)
                && snapshot.metadata.parent.is_some()
            {
                return id;
            }
        }
        assert!(
            Instant::now() < deadline,
            "child session metadata never appeared"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn wait_for_session_snapshot(
    fixture: &TestFixture,
    id: &str,
    predicate: impl Fn(&SessionSnapshot) -> bool,
    description: &str,
) -> SessionSnapshot {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut last: String;
    loop {
        match fixture.try_snapshot_session(id) {
            Ok(snapshot) if predicate(&snapshot) && consistent(&snapshot) => return snapshot,
            Ok(_) => last = "snapshot did not satisfy the predicate".to_owned(),
            Err(error) => last = error,
        }
        assert!(Instant::now() < deadline, "{description}: {last}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn wait_for_project_config_condition(
    fixture: &TestFixture,
    key: &str,
    condition: impl Fn(Option<&str>) -> bool,
    description: &str,
) {
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let value = fixture.project_config_value(key);
        if condition(value.as_deref()) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{description}: project config {key} is {value:?}"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}

pub fn wait_for_project_config_value(fixture: &TestFixture, key: &str, expected: Option<&str>) {
    wait_for_project_config_condition(
        fixture,
        key,
        |value| value == expected,
        &format!("project config {key} becomes {expected:?}"),
    );
}

pub fn turn_boundaries(entries: &[lh_core::api::session::MessageEntry]) -> usize {
    entries
        .iter()
        .filter(|entry| {
            matches!(
                lh_core::api::session::decode_entry(entry),
                lh_core::api::session::EntryPayload::TurnBoundary
            )
        })
        .count()
}

pub fn consistent(snapshot: &SessionSnapshot) -> bool {
    let ordinals: BTreeSet<i64> = snapshot.all.iter().map(|entry| entry.ordinal.0).collect();
    snapshot
        .active
        .iter()
        .all(|entry| ordinals.contains(&entry.ordinal.0))
}

pub fn user_texts(entries: &[lh_core::api::session::MessageEntry]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| match lh_core::api::session::decode_entry(entry) {
            lh_core::api::session::EntryPayload::UserMessage(text) => Some(text),
            _ => None,
        })
        .collect()
}

pub fn graph_signature(
    entries: &[lh_core::api::session::MessageEntry],
) -> Vec<(lh_core::api::session::EntryKind, Option<usize>, String)> {
    let positions: HashMap<i64, usize> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.ordinal.0, index))
        .collect();
    entries
        .iter()
        .map(|entry| {
            (
                entry.kind,
                entry
                    .parent
                    .and_then(|parent| positions.get(&parent.0).copied()),
                entry.payload.clone(),
            )
        })
        .collect()
}

pub async fn query_strings(db_path: &Path, sql: &str) -> Vec<String> {
    query_rows(db_path, sql, |row| row.get(0))
}

pub async fn query_i64s(db_path: &Path, sql: &str) -> Vec<i64> {
    query_rows(db_path, sql, |row| row.get(0))
}

fn query_rows<T>(
    db_path: &Path,
    sql: &str,
    decode: impl Fn(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Vec<T> {
    let connection = open_database(db_path);
    let mut statement = connection
        .prepare(sql)
        .unwrap_or_else(|error| panic!("query {sql} failed on {}: {error}", db_path.display()));
    statement
        .query_map((), decode)
        .and_then(Iterator::collect)
        .unwrap_or_else(|error| panic!("row read failed for {sql}: {error}"))
}

pub async fn query_count(db_path: &Path, sql: &str) -> i64 {
    query_i64s(db_path, sql)
        .await
        .into_iter()
        .next()
        .unwrap_or(0)
}

pub async fn execute_statements(db_path: &Path, statements: &[&str]) {
    execute_on(&open_database(db_path), db_path, statements);
}

pub async fn execute_statements_without_checkpoint(db_path: &Path, statements: &[&str]) {
    let connection = open_database(db_path);
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .and_then(|()| connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true))
        .unwrap_or_else(|error| panic!("failed to keep the log of {}: {error}", db_path.display()));
    execute_on(&connection, db_path, statements);
}

fn execute_on(connection: &rusqlite::Connection, db_path: &Path, statements: &[&str]) {
    for statement in statements {
        connection
            .execute_batch(statement)
            .unwrap_or_else(|error| panic!("{statement} failed in {}: {error}", db_path.display()));
    }
}

pub async fn user_version(db_path: &Path) -> i64 {
    query_i64s(db_path, "PRAGMA user_version")
        .await
        .into_iter()
        .next()
        .unwrap_or(0)
}

pub async fn recreate_table_with_legacy_variants(
    db_path: &Path,
    table: &str,
    replacements: &[(&str, &str)],
) {
    let sql = query_strings(
        db_path,
        &format!("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = '{table}'"),
    )
    .await
    .into_iter()
    .next()
    .unwrap_or_else(|| panic!("missing table {table} in {}", db_path.display()));
    let mut legacy_sql = sql;
    for (current, legacy) in replacements {
        legacy_sql = legacy_sql.replace(current, legacy);
    }
    execute_statements(db_path, &[&format!("DROP TABLE {table}")]).await;
    execute_statements(db_path, &[&legacy_sql]).await;
}

fn open_database(db_path: &Path) -> rusqlite::Connection {
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    rusqlite::Connection::open(db_path)
        .and_then(|connection| {
            connection.busy_timeout(BUSY_DATABASE_PATIENCE)?;
            Ok(connection)
        })
        .unwrap_or_else(|error| panic!("failed to open {}: {error}", db_path.display()))
}

pub(super) fn escape_sql(value: &str) -> String {
    value.replace('\'', "''")
}
