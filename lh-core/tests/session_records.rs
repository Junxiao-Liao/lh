#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    num::NonZeroU16,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{project_state::ensure_state_tree, session_store::*};
use rusqlite::Connection;

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("lh-records-{}-{time}-{serial}", std::process::id()));
        fs::create_dir(&root).unwrap();
        ensure_state_tree(&root).unwrap();
        Self(root)
    }

    fn directory(&self) -> PathBuf {
        self.0.join(".agents/sessions")
    }
    fn path(&self) -> PathBuf {
        self.directory().join("test.db")
    }
    fn open(&self) -> SessionStore {
        SessionStore::open(
            &self.directory(),
            &SessionId::new("test").unwrap(),
            TimestampMs(100),
        )
        .unwrap()
    }
    fn sql(&self) -> Connection {
        let connection = Connection::open(self.path()).unwrap();
        connection
            .pragma_update(None, "foreign_keys", true)
            .unwrap();
        connection
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn page(size: u16) -> NonZeroU16 {
    NonZeroU16::new(size).unwrap()
}

#[test]
fn every_record_and_enumerated_value_survives_reopen() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let initial = store.metadata().unwrap();
    assert_eq!(
        initial,
        SessionMetadata {
            id: SessionId::new("test").unwrap(),
            title: None,
            active_leaf: None,
            created_at: TimestampMs(100),
            updated_at: TimestampMs(100)
        }
    );
    let kinds = [
        EntryKind::UserMessage,
        EntryKind::AssistantMessage,
        EntryKind::ToolCall,
        EntryKind::ToolResult,
        EntryKind::TurnBoundary,
        EntryKind::CompactionSummary,
    ];
    let entries: Vec<_> = kinds
        .into_iter()
        .map(|kind| {
            store
                .append_entry(kind, r#"{"text":"hello 世界"}"#, TimestampMs(101))
                .unwrap()
        })
        .collect();
    for pair in entries.windows(2) {
        assert_eq!(pair[1].parent, Some(pair[0].ordinal));
    }
    assert!(matches!(
        store.set_title("", TimestampMs(102)),
        Err(StoreError::InvalidTitle)
    ));
    store
        .set_title("first user message", TimestampMs(102))
        .unwrap();
    let metadata = store.metadata().unwrap();
    let pending = store
        .admit_input(r#"{"text":"pending"}"#, TimestampMs(103))
        .unwrap();
    let delivered = store
        .admit_input(r#"{"text":"delivered"}"#, TimestampMs(104))
        .unwrap();
    let delivered = store
        .deliver_input(delivered.sequence, entries[0].ordinal, TimestampMs(105))
        .unwrap();
    assert_eq!(
        delivered.state,
        InputState::Delivered {
            entry: entries[0].ordinal,
            at: TimestampMs(105)
        }
    );
    let creation = store
        .start_epoch(entries[0].ordinal, EpochReason::Creation, TimestampMs(106))
        .unwrap();
    let completed = store
        .complete_epoch(creation.sequence, TimestampMs(107))
        .unwrap();
    let reduction = store
        .start_epoch(entries[5].ordinal, EpochReason::Reduction, TimestampMs(108))
        .unwrap();
    let artifact = ArtifactRecord {
        id: ArtifactId::new("output-1").unwrap(),
        path: "tools/output.txt".into(),
        byte_count: ByteCount(12345),
        created_at: TimestampMs(109),
    };
    store.record_artifact(&artifact).unwrap();
    drop(store);

    let store = fixture.open();
    assert_eq!(store.metadata().unwrap(), metadata);
    assert_eq!(store.entries_after(None, page(10)).unwrap(), entries);
    assert_eq!(
        store.input(pending.sequence).unwrap(),
        Some(pending.clone())
    );
    assert_eq!(store.input(delivered.sequence).unwrap(), Some(delivered));
    assert_eq!(
        store.pending_inputs_after(None, page(10)).unwrap(),
        vec![pending]
    );
    assert_eq!(store.epoch(completed.sequence).unwrap(), Some(completed));
    assert_eq!(store.epoch(reduction.sequence).unwrap(), Some(reduction));
    assert_eq!(store.artifact(&artifact.id).unwrap(), Some(artifact));
    assert!(!fixture.directory().join("test").exists());
}

#[test]
fn leaf_changes_preserve_branches_and_pagination_order() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let root = store
        .append_entry(EntryKind::UserMessage, "{}", TimestampMs(1))
        .unwrap();
    let old = store
        .append_entry(EntryKind::AssistantMessage, "{}", TimestampMs(2))
        .unwrap();
    store
        .set_active_leaf(Some(root.ordinal), TimestampMs(3))
        .unwrap();
    let new = store
        .append_entry(EntryKind::AssistantMessage, "{}", TimestampMs(4))
        .unwrap();
    assert_eq!(new.parent, Some(root.ordinal));
    assert!(new.ordinal > old.ordinal);
    drop(store);
    let mut store = fixture.open();
    assert_eq!(store.metadata().unwrap().active_leaf, Some(new.ordinal));
    assert_eq!(store.entry(old.ordinal).unwrap(), Some(old.clone()));
    assert_eq!(
        store.entries_after(None, page(1)).unwrap(),
        vec![root.clone()]
    );
    assert_eq!(
        store.entries_after(Some(root.ordinal), page(1)).unwrap(),
        vec![old.clone()]
    );
    assert_eq!(
        store.entries_after(Some(old.ordinal), page(1)).unwrap(),
        vec![new.clone()]
    );
    assert!(
        store
            .entries_after(Some(new.ordinal), page(1))
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .set_active_leaf(Some(EntryOrdinal(999)), TimestampMs(5))
            .is_err()
    );
    assert_eq!(store.metadata().unwrap().active_leaf, Some(new.ordinal));
    store.set_active_leaf(None, TimestampMs(6)).unwrap();
    assert_eq!(
        store
            .append_entry(EntryKind::UserMessage, "{}", TimestampMs(7))
            .unwrap()
            .parent,
        None
    );
}

#[test]
fn admissions_remain_ordered_and_delivery_cannot_be_repeated() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let first = store.admit_input("{}", TimestampMs(10)).unwrap();
    let second = store.admit_input("{}", TimestampMs(10)).unwrap();
    drop(store);
    let mut store = fixture.open();
    assert_eq!(
        store.pending_inputs_after(None, page(1)).unwrap(),
        vec![first.clone()]
    );
    assert_eq!(
        store
            .pending_inputs_after(Some(first.sequence), page(1))
            .unwrap(),
        vec![second.clone()]
    );
    assert!(
        store
            .deliver_input(first.sequence, EntryOrdinal(999), TimestampMs(11))
            .is_err()
    );
    assert_eq!(store.input(first.sequence).unwrap(), Some(first.clone()));
    let entry = store
        .append_entry(EntryKind::UserMessage, "{}", TimestampMs(12))
        .unwrap();
    for input in [first, second] {
        store
            .deliver_input(input.sequence, entry.ordinal, TimestampMs(13))
            .unwrap();
        assert!(matches!(
            store.deliver_input(input.sequence, entry.ordinal, TimestampMs(14)),
            Err(StoreError::InputNotPending { sequence }) if sequence == input.sequence
        ));
    }
    assert!(
        store
            .pending_inputs_after(None, page(10))
            .unwrap()
            .is_empty()
    );
    assert!(store.input(AdmissionSeq(999)).unwrap().is_none());
}

#[test]
fn empty_previous_schema_migrates_and_reopening_is_idempotent() {
    let fixture = Fixture::new();
    let connection = fixture.sql();
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        0
    );
    drop(connection);
    let mut store = fixture.open();
    let entry = store
        .append_entry(EntryKind::UserMessage, "{}", TimestampMs(5))
        .unwrap();
    drop(store);
    let connection = fixture.sql();
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        connection
            .pragma_query_value(None, "journal_mode", |row| row.get::<_, String>(0))
            .unwrap(),
        "wal"
    );
    drop(connection);
    for _ in 0..3 {
        assert_eq!(
            fixture.open().entry(entry.ordinal).unwrap(),
            Some(entry.clone())
        );
    }
}

#[test]
fn newer_schema_is_refused_without_modifying_the_file() {
    let fixture = Fixture::new();
    let connection = fixture.sql();
    connection.execute_batch("CREATE TABLE future (value TEXT); INSERT INTO future VALUES ('keep'); PRAGMA user_version = 2;").unwrap();
    drop(connection);
    let before = fs::read(fixture.path()).unwrap();
    assert!(matches!(
        SessionStore::open(
            &fixture.directory(),
            &SessionId::new("test").unwrap(),
            TimestampMs(0)
        ),
        Err(StoreError::NewerSchema {
            found: 2,
            supported: 1,
            ..
        })
    ));
    assert_eq!(fs::read(fixture.path()).unwrap(), before);
    assert!(!fixture.directory().join("test.db-wal").exists());
}

#[test]
fn failed_migration_rolls_back_schema_and_version() {
    let fixture = Fixture::new();
    let connection = fixture.sql();
    connection.execute_batch("CREATE TABLE durable_input (keep TEXT); INSERT INTO durable_input VALUES ('original');").unwrap();
    assert!(
        SessionStore::open(
            &fixture.directory(),
            &SessionId::new("test").unwrap(),
            TimestampMs(0)
        )
        .is_err()
    );
    assert_eq!(
        connection
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'table'",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
    assert_eq!(
        connection
            .query_row("SELECT keep FROM durable_input", [], |row| row
                .get::<_, String>(0))
            .unwrap(),
        "original"
    );
}

#[test]
fn append_rolls_back_when_the_leaf_update_fails() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let before = store.metadata().unwrap();
    fixture.sql().execute_batch("CREATE TRIGGER reject_leaf BEFORE UPDATE ON session_metadata BEGIN SELECT RAISE(ABORT, 'injected failure'); END;").unwrap();
    assert!(
        store
            .append_entry(EntryKind::UserMessage, "{}", TimestampMs(200))
            .is_err()
    );
    assert_eq!(store.metadata().unwrap(), before);
    assert!(store.entries_after(None, page(10)).unwrap().is_empty());
}

#[test]
fn constraints_reject_invalid_domains_references_and_mutations() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let entry = store
        .append_entry(EntryKind::UserMessage, "{}", TimestampMs(1))
        .unwrap();
    let connection = fixture.sql();
    for sql in [
        "INSERT INTO message_entry VALUES (2, NULL, 'unknown', '{}', 1)",
        "INSERT INTO message_entry VALUES (2, 999, 'user_message', '{}', 1)",
        "INSERT INTO message_entry VALUES (2, 2, 'user_message', '{}', 1)",
        "INSERT INTO message_entry VALUES (2, NULL, 'user_message', 'not json', 1)",
        "INSERT INTO message_entry VALUES (2, NULL, 'user_message', '{}', 'bad time')",
        "UPDATE message_entry SET payload = 'null'",
        "DELETE FROM message_entry",
        "INSERT INTO session_metadata VALUES ('second', NULL, NULL, 1, 1)",
        "UPDATE session_metadata SET active_leaf = 999",
        "INSERT INTO durable_input VALUES (1, '{}', 1, 1, NULL)",
        "INSERT INTO durable_input VALUES (1, '{}', 1, NULL, 2)",
        "INSERT INTO context_epoch VALUES (1, 1, 'unknown', 1, NULL)",
        "INSERT INTO context_epoch VALUES (1, 999, 'creation', 1, NULL)",
        "INSERT INTO artifact VALUES ('id', 'file', -1, 1)",
    ] {
        let error = connection.execute_batch(sql).unwrap_err();
        assert_eq!(
            error.sqlite_error_code(),
            Some(rusqlite::ErrorCode::ConstraintViolation),
            "{sql}: {error}"
        );
    }
    let epoch = store
        .start_epoch(entry.ordinal, EpochReason::Creation, TimestampMs(2))
        .unwrap();
    store
        .complete_epoch(epoch.sequence, TimestampMs(3))
        .unwrap();
    assert!(matches!(
        store.complete_epoch(epoch.sequence, TimestampMs(4)),
        Err(StoreError::EpochNotOpen { sequence }) if sequence == epoch.sequence
    ));
    assert!(matches!(
        store.complete_epoch(EpochSeq(999), TimestampMs(4)),
        Err(StoreError::EpochNotOpen {
            sequence: EpochSeq(999)
        })
    ));
    assert!(
        store
            .append_entry(EntryKind::UserMessage, "invalid", TimestampMs(5))
            .is_err()
    );
    assert_eq!(store.metadata().unwrap().active_leaf, Some(entry.ordinal));
}

#[test]
fn artifact_paths_and_ids_are_validated_and_natural_keys_are_unique() {
    for id in ["", "../other", "a/b", "a\\b", ".", "a.db", "é"] {
        assert!(SessionId::new(id).is_err());
    }
    assert!(SessionId::new("x".repeat(129)).is_err());
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let artifact = ArtifactRecord {
        id: ArtifactId::new("one").unwrap(),
        path: "output.txt".into(),
        byte_count: ByteCount(1),
        created_at: TimestampMs(1),
    };
    for path in [
        "",
        "/absolute",
        "../outside",
        "a/../outside",
        ".",
        "a//b",
        "a/./b",
        "a\\b",
        "a\0b",
    ] {
        assert!(matches!(
            store.record_artifact(&ArtifactRecord {
                path: path.into(),
                ..artifact.clone()
            }),
            Err(StoreError::InvalidArtifactPath(_))
        ));
    }
    store.record_artifact(&artifact).unwrap();
    assert!(
        store
            .record_artifact(&ArtifactRecord {
                id: ArtifactId::new("two").unwrap(),
                ..artifact.clone()
            })
            .is_err()
    );
    assert!(
        store
            .record_artifact(&ArtifactRecord {
                path: "different.txt".into(),
                ..artifact.clone()
            })
            .is_err()
    );
    assert_eq!(store.artifact(&artifact.id).unwrap(), Some(artifact));
}

#[test]
fn project_location_can_change_without_a_workspace_identity_record() {
    let source = Fixture::new();
    let mut store = source.open();
    let entry = store
        .append_entry(EntryKind::UserMessage, "{}", TimestampMs(1))
        .unwrap();
    drop(store);
    let destination = Fixture::new();
    fs::copy(source.path(), destination.path()).unwrap();
    assert_eq!(
        destination.open().entry(entry.ordinal).unwrap(),
        Some(entry)
    );
    fs::copy(
        destination.path(),
        destination.directory().join("renamed.db"),
    )
    .unwrap();
    assert!(matches!(
        SessionStore::open(
            &destination.directory(),
            &SessionId::new("renamed").unwrap(),
            TimestampMs(0)
        ),
        Err(StoreError::SessionMismatch { .. })
    ));
}
