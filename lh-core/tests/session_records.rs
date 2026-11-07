#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    num::NonZeroU16,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{project_state::ensure_state_tree, session_store::*};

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
    async fn open(&self) -> SessionStore {
        SessionStore::open(
            &self.directory(),
            &SessionId::new("test").unwrap(),
            TimestampMs(100),
        )
        .await
        .unwrap()
    }
    async fn raw(&self) -> turso::Connection {
        turso::Builder::new_local(self.path().to_str().unwrap())
            .build()
            .await
            .unwrap()
            .connect()
            .unwrap()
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

#[tokio::test]
async fn every_record_and_enumerated_value_survives_reopen() {
    let fixture = Fixture::new();
    let mut store = fixture.open().await;
    let initial = store.metadata().await.unwrap();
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
    let mut entries = Vec::new();
    for kind in kinds {
        entries.push(
            store
                .append_entry(kind, r#"{"text":"hello 世界"}"#, TimestampMs(101))
                .await
                .unwrap(),
        );
    }
    for pair in entries.windows(2) {
        assert_eq!(pair[1].parent, Some(pair[0].ordinal));
    }
    assert!(matches!(
        store.set_title("", TimestampMs(102)).await,
        Err(StoreError::InvalidTitle)
    ));
    store
        .set_title("first user message", TimestampMs(102))
        .await
        .unwrap();
    let metadata = store.metadata().await.unwrap();
    let pending = store
        .admit_input(r#"{"text":"pending"}"#, TimestampMs(103))
        .await
        .unwrap();
    let delivered = store
        .admit_input(r#"{"text":"delivered"}"#, TimestampMs(104))
        .await
        .unwrap();
    let delivered = store
        .deliver_input(delivered.sequence, entries[0].ordinal, TimestampMs(105))
        .await
        .unwrap();
    assert_eq!(
        delivered.state,
        InputState::Delivered {
            entry: entries[0].ordinal,
            at: TimestampMs(105)
        }
    );
    let creation = store
        .start_live_context(
            entries[0].ordinal,
            ContextReason::Creation,
            TimestampMs(106),
        )
        .await
        .unwrap();
    let completed = store
        .complete_live_context(creation.sequence, TimestampMs(107))
        .await
        .unwrap();
    let compaction = store
        .start_live_context(
            entries[5].ordinal,
            ContextReason::Compaction,
            TimestampMs(108),
        )
        .await
        .unwrap();
    let output = OutputFile {
        id: OutputFileId::new("output-1").unwrap(),
        path: "tools/output.txt".into(),
        byte_count: ByteCount(12345),
        created_at: TimestampMs(109),
    };
    store.record_output_file(&output).await.unwrap();
    drop(store);

    let store = fixture.open().await;
    assert_eq!(store.metadata().await.unwrap(), metadata);
    assert_eq!(store.entries_after(None, page(10)).await.unwrap(), entries);
    assert_eq!(
        store.input(pending.sequence).await.unwrap(),
        Some(pending.clone())
    );
    assert_eq!(
        store.input(delivered.sequence).await.unwrap(),
        Some(delivered)
    );
    assert_eq!(
        store.pending_inputs_after(None, page(10)).await.unwrap(),
        vec![pending]
    );
    assert_eq!(
        store.live_context(completed.sequence).await.unwrap(),
        Some(completed)
    );
    assert_eq!(
        store.live_context(compaction.sequence).await.unwrap(),
        Some(compaction)
    );
    assert_eq!(store.output_file(&output.id).await.unwrap(), Some(output));
    assert!(!fixture.directory().join("test").exists());
}

#[tokio::test]
async fn leaf_changes_preserve_branches_and_pagination_order() {
    let fixture = Fixture::new();
    let mut store = fixture.open().await;
    let root = store
        .append_entry(EntryKind::UserMessage, "{}", TimestampMs(1))
        .await
        .unwrap();
    let old = store
        .append_entry(EntryKind::AssistantMessage, "{}", TimestampMs(2))
        .await
        .unwrap();
    store
        .set_active_leaf(Some(root.ordinal), TimestampMs(3))
        .await
        .unwrap();
    let new = store
        .append_entry(EntryKind::AssistantMessage, "{}", TimestampMs(4))
        .await
        .unwrap();
    assert_eq!(new.parent, Some(root.ordinal));
    assert!(new.ordinal > old.ordinal);
    drop(store);
    let mut store = fixture.open().await;
    assert_eq!(
        store.metadata().await.unwrap().active_leaf,
        Some(new.ordinal)
    );
    assert_eq!(store.entry(old.ordinal).await.unwrap(), Some(old.clone()));
    assert_eq!(
        store.entries_after(None, page(1)).await.unwrap(),
        vec![root.clone()]
    );
    assert_eq!(
        store
            .entries_after(Some(root.ordinal), page(1))
            .await
            .unwrap(),
        vec![old.clone()]
    );
    assert_eq!(
        store
            .entries_after(Some(old.ordinal), page(1))
            .await
            .unwrap(),
        vec![new.clone()]
    );
    assert!(
        store
            .entries_after(Some(new.ordinal), page(1))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .set_active_leaf(Some(EntryOrdinal(999)), TimestampMs(5))
            .await
            .is_err()
    );
    assert_eq!(
        store.metadata().await.unwrap().active_leaf,
        Some(new.ordinal)
    );
    store.set_active_leaf(None, TimestampMs(6)).await.unwrap();
    assert_eq!(
        store
            .append_entry(EntryKind::UserMessage, "{}", TimestampMs(7))
            .await
            .unwrap()
            .parent,
        None
    );
}

#[tokio::test]
async fn admissions_remain_ordered_and_delivery_cannot_be_repeated() {
    let fixture = Fixture::new();
    let mut store = fixture.open().await;
    let first = store.admit_input("{}", TimestampMs(10)).await.unwrap();
    let second = store.admit_input("{}", TimestampMs(10)).await.unwrap();
    drop(store);
    let mut store = fixture.open().await;
    assert_eq!(
        store.pending_inputs_after(None, page(1)).await.unwrap(),
        vec![first.clone()]
    );
    assert_eq!(
        store
            .pending_inputs_after(Some(first.sequence), page(1))
            .await
            .unwrap(),
        vec![second.clone()]
    );
    assert!(
        store
            .deliver_input(first.sequence, EntryOrdinal(999), TimestampMs(11))
            .await
            .is_err()
    );
    assert_eq!(
        store.input(first.sequence).await.unwrap(),
        Some(first.clone())
    );
    let entry = store
        .append_entry(EntryKind::UserMessage, "{}", TimestampMs(12))
        .await
        .unwrap();
    for input in [first, second] {
        store
            .deliver_input(input.sequence, entry.ordinal, TimestampMs(13))
            .await
            .unwrap();
        assert!(matches!(
            store
                .deliver_input(input.sequence, entry.ordinal, TimestampMs(14))
                .await,
            Err(StoreError::InputNotPending { sequence }) if sequence == input.sequence
        ));
    }
    assert!(
        store
            .pending_inputs_after(None, page(10))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(store.input(AdmissionSeq(999)).await.unwrap().is_none());
}

#[tokio::test]
async fn fresh_databases_initialize_and_reopening_is_idempotent() {
    let fixture = Fixture::new();
    assert!(!fixture.path().exists());
    let mut store = fixture.open().await;
    let entry = store
        .append_entry(EntryKind::UserMessage, "{}", TimestampMs(5))
        .await
        .unwrap();
    drop(store);
    assert!(fixture.path().exists());
    for _ in 0..3 {
        assert_eq!(
            fixture.open().await.entry(entry.ordinal).await.unwrap(),
            Some(entry.clone())
        );
    }
}

#[tokio::test]
async fn foreign_tables_are_adopted_but_a_colliding_table_is_refused() {
    let fixture = Fixture::new();
    {
        let raw = fixture.raw().await;
        raw.execute("CREATE TABLE future (value TEXT)", ())
            .await
            .unwrap();
        raw.execute("INSERT INTO future VALUES ('keep')", ())
            .await
            .unwrap();
    }
    let mut store = fixture.open().await;
    store
        .append_entry(EntryKind::UserMessage, "{}", TimestampMs(1))
        .await
        .unwrap();
    drop(store);
    let raw = fixture.raw().await;
    let mut rows = raw.query("SELECT value FROM future", ()).await.unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get_value(0).unwrap(), turso::Value::Text("keep".into()));

    let fixture = Fixture::new();
    {
        let raw = fixture.raw().await;
        raw.execute("CREATE TABLE durable_input (keep TEXT)", ())
            .await
            .unwrap();
        raw.execute("INSERT INTO durable_input VALUES ('original')", ())
            .await
            .unwrap();
    }
    assert!(matches!(
        SessionStore::open(
            &fixture.directory(),
            &SessionId::new("test").unwrap(),
            TimestampMs(0)
        )
        .await,
        Err(StoreError::Database { .. })
    ));
    let raw = fixture.raw().await;
    let mut rows = raw
        .query("SELECT keep FROM durable_input", ())
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(
        row.get_value(0).unwrap(),
        turso::Value::Text("original".into())
    );
}

#[tokio::test]
async fn append_rolls_back_when_the_leaf_update_fails() {
    let fixture = Fixture::new();
    let mut store = fixture.open().await;
    let before = store.metadata().await.unwrap();
    {
        let raw = fixture.raw().await;
        raw.execute(
            "CREATE TRIGGER reject_leaf BEFORE UPDATE ON session_metadata \
             BEGIN SELECT RAISE(ABORT, 'injected failure'); END",
            (),
        )
        .await
        .unwrap();
    }
    assert!(
        store
            .append_entry(EntryKind::UserMessage, "{}", TimestampMs(200))
            .await
            .is_err()
    );
    assert_eq!(store.metadata().await.unwrap(), before);
    assert!(
        store
            .entries_after(None, page(10))
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn enum_domains_payloads_and_references_are_enforced() {
    let fixture = Fixture::new();
    let mut store = fixture.open().await;
    let entry = store
        .append_entry(EntryKind::UserMessage, "{}", TimestampMs(1))
        .await
        .unwrap();
    {
        let raw = fixture.raw().await;
        assert!(
            raw.execute(
                "INSERT INTO message_entry (parent_ordinal, kind, payload, created_at_ms) \
                 VALUES (NULL, 'unknown', '{}', 1)",
                (),
            )
            .await
            .is_err()
        );
        assert!(
            raw.execute(
                "INSERT INTO live_context (start_entry, reason, started_at_ms) \
                 VALUES (1, 'unknown', 1)",
                (),
            )
            .await
            .is_err()
        );
    }
    assert!(matches!(
        store
            .append_entry(EntryKind::UserMessage, "not json", TimestampMs(2))
            .await,
        Err(StoreError::InvalidPayload)
    ));
    assert!(matches!(
        store.admit_input("not json", TimestampMs(2)).await,
        Err(StoreError::InvalidPayload)
    ));
    assert!(matches!(
        store
            .set_active_leaf(Some(EntryOrdinal(999)), TimestampMs(3))
            .await,
        Err(StoreError::UnknownEntry {
            ordinal: EntryOrdinal(999)
        })
    ));
    let input = store.admit_input("{}", TimestampMs(4)).await.unwrap();
    assert!(matches!(
        store
            .deliver_input(input.sequence, EntryOrdinal(999), TimestampMs(5))
            .await,
        Err(StoreError::UnknownEntry { .. })
    ));
    assert!(matches!(
        store
            .start_live_context(EntryOrdinal(999), ContextReason::Creation, TimestampMs(6))
            .await,
        Err(StoreError::UnknownEntry { .. })
    ));
    let context = store
        .start_live_context(entry.ordinal, ContextReason::Creation, TimestampMs(8))
        .await
        .unwrap();
    store
        .complete_live_context(context.sequence, TimestampMs(9))
        .await
        .unwrap();
    assert!(matches!(
        store
            .complete_live_context(context.sequence, TimestampMs(10))
            .await,
        Err(StoreError::ContextNotOpen { sequence }) if sequence == context.sequence
    ));
    assert!(matches!(
        store
            .complete_live_context(ContextSeq(999), TimestampMs(10))
            .await,
        Err(StoreError::ContextNotOpen {
            sequence: ContextSeq(999)
        })
    ));
    assert_eq!(
        store.metadata().await.unwrap().active_leaf,
        Some(entry.ordinal)
    );
}

#[tokio::test]
async fn grants_keep_their_natural_key_unique() {
    let fixture = Fixture::new();
    let mut store = fixture.open().await;
    let first = store
        .record_grant(&GrantColumns::path("src/**"), TimestampMs(1))
        .await
        .unwrap();
    let again = store
        .record_grant(&GrantColumns::path("src/**"), TimestampMs(2))
        .await
        .unwrap();
    assert_eq!(first.id, again.id);
    assert_eq!(store.grants().await.unwrap().len(), 1);
    store.revoke_grant(first.id).await.unwrap();
    assert!(store.grants().await.unwrap().is_empty());
}

#[tokio::test]
async fn output_paths_and_ids_are_validated_and_natural_keys_are_unique() {
    for id in ["", "../other", "a/b", "a\\b", ".", "a.db", "é"] {
        assert!(SessionId::new(id).is_err());
    }
    assert!(SessionId::new("x".repeat(129)).is_err());
    let fixture = Fixture::new();
    let mut store = fixture.open().await;
    let output = OutputFile {
        id: OutputFileId::new("one").unwrap(),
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
            store
                .record_output_file(&OutputFile {
                    path: path.into(),
                    ..output.clone()
                })
                .await,
            Err(StoreError::InvalidOutputPath(_))
        ));
    }
    store.record_output_file(&output).await.unwrap();
    assert!(
        store
            .record_output_file(&OutputFile {
                id: OutputFileId::new("two").unwrap(),
                ..output.clone()
            })
            .await
            .is_err()
    );
    assert!(
        store
            .record_output_file(&OutputFile {
                path: "different.txt".into(),
                ..output.clone()
            })
            .await
            .is_err()
    );
    assert_eq!(store.output_file(&output.id).await.unwrap(), Some(output));
}

#[tokio::test]
async fn project_location_can_change_without_a_workspace_identity_record() {
    let source = Fixture::new();
    let mut store = source.open().await;
    let entry = store
        .append_entry(EntryKind::UserMessage, "{}", TimestampMs(1))
        .await
        .unwrap();
    drop(store);
    let destination = Fixture::new();
    copy_database(&source.path(), &destination.path());
    assert_eq!(
        destination.open().await.entry(entry.ordinal).await.unwrap(),
        Some(entry)
    );
    copy_database(
        &destination.path(),
        &destination.directory().join("renamed.db"),
    );
    assert!(matches!(
        SessionStore::open(
            &destination.directory(),
            &SessionId::new("renamed").unwrap(),
            TimestampMs(0)
        )
        .await,
        Err(StoreError::SessionMismatch { .. })
    ));
}

fn copy_database(source: &PathBuf, destination: &PathBuf) {
    fs::copy(source, destination).unwrap();
    let source_wal = PathBuf::from(format!("{}-wal", source.display()));
    if source_wal.exists() {
        fs::copy(&source_wal, format!("{}-wal", destination.display())).unwrap();
    }
}
