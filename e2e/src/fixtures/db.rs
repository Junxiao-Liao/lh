use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
    time::{Duration, Instant},
};

use lh_core::api::{project_state::StagingDirectory, storage::copy_database_in_use};

use super::{config::SessionSnapshot, workspace::TestFixture};

const BUSY_DATABASE_PATIENCE: Duration = Duration::from_secs(10);
const LOCKED_BY_ANOTHER_PROCESS: &str = "Failed locking file";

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
    query_rows(db_path, sql, |row| row.get::<String>(0)).await
}

pub async fn query_i64s(db_path: &Path, sql: &str) -> Vec<i64> {
    query_rows(db_path, sql, |row| row.get::<i64>(0)).await
}

async fn query_rows<T>(
    db_path: &Path,
    sql: &str,
    decode: impl Fn(&turso::Row) -> Result<T, turso::Error>,
) -> Vec<T> {
    let readable = connect_for_reading(db_path).await;
    let mut rows = readable
        .connection
        .query(sql, ())
        .await
        .unwrap_or_else(|error| panic!("query {sql} failed on {}: {error}", db_path.display()));
    let mut values = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .unwrap_or_else(|error| panic!("row read failed for {sql}: {error}"))
    {
        values.push(
            decode(&row).unwrap_or_else(|error| panic!("column decode failed for {sql}: {error}")),
        );
    }
    values
}

pub async fn query_count(db_path: &Path, sql: &str) -> i64 {
    query_i64s(db_path, sql)
        .await
        .into_iter()
        .next()
        .unwrap_or(0)
}

pub async fn execute_statements_without_checkpoint(db_path: &Path, statements: &[&str]) {
    let raw = connect_turso(db_path).await;
    for statement in statements {
        raw.execute(statement, ())
            .await
            .unwrap_or_else(|error| panic!("{statement} failed in {}: {error}", db_path.display()));
    }
}

pub async fn execute_statements(db_path: &Path, statements: &[&str]) {
    execute_statements_without_checkpoint(db_path, statements).await;
    let raw = connect_turso(db_path).await;
    if let Ok(mut rows) = raw.query("PRAGMA wal_checkpoint(TRUNCATE)", ()).await {
        while let Ok(Some(_)) = rows.next().await {}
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

struct ReadableDatabase {
    connection: turso::Connection,
    _copy: Option<StagingDirectory>,
}

async fn connect_for_reading(db_path: &Path) -> ReadableDatabase {
    match open_database(db_path).await {
        Err(error) if error.to_string().contains(LOCKED_BY_ANOTHER_PROCESS) => {
            let directory = StagingDirectory::create(&std::env::temp_dir())
                .unwrap_or_else(|error| panic!("failed to create a directory: {error}"));
            let copy = directory.path().join("copy.db");
            copy_database_in_use(db_path, &copy)
                .await
                .unwrap_or_else(|error| panic!("failed to copy {}: {error}", db_path.display()));
            ReadableDatabase {
                connection: connect_turso(&copy).await,
                _copy: Some(directory),
            }
        }
        _ => ReadableDatabase {
            connection: connect_turso(db_path).await,
            _copy: None,
        },
    }
}

async fn open_database(db_path: &Path) -> Result<turso::Database, turso::Error> {
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let path_str = db_path
        .to_str()
        .unwrap_or_else(|| panic!("database path is not UTF-8: {}", db_path.display()));
    let one_process_at_a_time = cfg!(windows)
        || std::env::var("LH_DB_LEASE_POLICY").is_ok_and(|policy| policy == "exclusive");
    turso::Builder::new_local(path_str)
        .experimental_multiprocess_wal(!one_process_at_a_time)
        .build()
        .await
}

async fn connect_turso(db_path: &Path) -> turso::Connection {
    let deadline = Instant::now() + BUSY_DATABASE_PATIENCE;
    let db = loop {
        match open_database(db_path).await {
            Ok(db) => break db,
            Err(error) if Instant::now() < deadline && is_in_use(&error) => {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            Err(error) => panic!("failed to open {}: {error}", db_path.display()),
        }
    };
    let conn = db
        .connect()
        .unwrap_or_else(|error| panic!("failed to connect {}: {error}", db_path.display()));
    if let Ok(mut rows) = conn.query("PRAGMA busy_timeout = 5000", ()).await {
        while let Ok(Some(_)) = rows.next().await {}
    }
    conn
}

fn is_in_use(error: &turso::Error) -> bool {
    let message = error.to_string();
    [
        "duplicate same-process shared WAL",
        "database is locked",
        LOCKED_BY_ANOTHER_PROCESS,
        "busy",
    ]
    .iter()
    .any(|part| message.contains(part))
}

pub(super) fn escape_sql(value: &str) -> String {
    value.replace('\'', "''")
}
