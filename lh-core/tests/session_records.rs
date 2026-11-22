#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    num::NonZeroU16,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use lh_core::{
    bootstrap,
    testing::entry_tree::{EntryKind, EntryOrdinal, EntryTree, EntryTreeError},
    testing::input_admission::{AdmissionSeq, InputAdmission, InputAdmissionError, InputState},
    testing::project_state::ensure_state_tree,
    testing::session::{
        Session, SessionError, SessionMetadata,
        turn_loop::{ContextReason, ContextSeq, LiveContextError, LiveContexts},
    },
    testing::store::{DatabaseError, SessionDatabase, SessionId, TimestampMs},
    testing::tools::{
        ApprovalDecisions, ByteCount, GrantColumns, NewApprovalDecision, OutputFile,
        OutputFileError, OutputFileId, OutputFiles, SessionGrants,
    },
};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);

struct Stores {
    session: Session,
    entries: EntryTree,
    inputs: InputAdmission,
    contexts: LiveContexts,
    outputs: OutputFiles,
    grants: SessionGrants,
    decisions: ApprovalDecisions,
}

impl Stores {
    fn from(database: SessionDatabase) -> Self {
        Self {
            session: Session::new(&database),
            entries: EntryTree::new(&database),
            inputs: InputAdmission::new(&database),
            contexts: LiveContexts::new(&database),
            outputs: OutputFiles::new(&database),
            grants: SessionGrants::new(&database),
            decisions: ApprovalDecisions::new(&database),
        }
    }
}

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
    async fn stores(&self) -> Stores {
        Stores::from(
            bootstrap::open_session(
                &self.directory(),
                &SessionId::new("test").unwrap(),
                TimestampMs(100),
            )
            .await
            .unwrap(),
        )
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
    let stores = fixture.stores().await;
    let initial = stores.session.metadata().await.unwrap();
    assert_eq!(
        initial,
        SessionMetadata {
            id: SessionId::new("test").unwrap(),
            title: None,
            model: None,
             parent: None,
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
            stores
                .entries
                .append(kind, r#"{"text":"hello 世界"}"#, TimestampMs(101))
                .await
                .unwrap(),
        );
    }
    for pair in entries.windows(2) {
        assert_eq!(pair[1].parent, Some(pair[0].ordinal));
    }
    assert!(matches!(
        stores.session.set_title("", TimestampMs(102)).await,
        Err(SessionError::InvalidTitle)
    ));
    stores
        .session
        .set_title("first user message", TimestampMs(102))
        .await
        .unwrap();
    let metadata = stores.session.metadata().await.unwrap();
    let pending = stores
        .inputs
        .admit(r#"{"text":"pending"}"#, TimestampMs(103))
        .await
        .unwrap();
    let delivered = stores
        .inputs
        .admit(r#"{"text":"delivered"}"#, TimestampMs(104))
        .await
        .unwrap();
    let delivered = stores
        .inputs
        .deliver(delivered.sequence, entries[0].ordinal, TimestampMs(105))
        .await
        .unwrap();
    assert_eq!(
        delivered.state,
        InputState::Delivered {
            entry: entries[0].ordinal,
            at: TimestampMs(105)
        }
    );
    let creation = stores
        .contexts
        .start(
            entries[0].ordinal,
            ContextReason::Creation,
            TimestampMs(106),
        )
        .await
        .unwrap();
    let completed = stores
        .contexts
        .complete(creation.sequence, TimestampMs(107))
        .await
        .unwrap();
    let compaction = stores
        .contexts
        .start(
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
    stores.outputs.record(&output).await.unwrap();
    drop(stores);

    let stores = fixture.stores().await;
    assert_eq!(stores.session.metadata().await.unwrap(), metadata);
    assert_eq!(
        stores.entries.entries_after(None, page(10)).await.unwrap(),
        entries
    );
    assert_eq!(
        stores.inputs.input(pending.sequence).await.unwrap(),
        Some(pending.clone())
    );
    assert_eq!(
        stores.inputs.input(delivered.sequence).await.unwrap(),
        Some(delivered)
    );
    assert_eq!(
        stores
            .inputs
            .pending_inputs_after(None, page(10))
            .await
            .unwrap(),
        vec![pending]
    );
    assert_eq!(
        stores
            .contexts
            .live_context(completed.sequence)
            .await
            .unwrap(),
        Some(completed)
    );
    assert_eq!(
        stores
            .contexts
            .live_context(compaction.sequence)
            .await
            .unwrap(),
        Some(compaction)
    );
    assert_eq!(
        stores.outputs.output_file(&output.id).await.unwrap(),
        Some(output)
    );
    assert!(!fixture.directory().join("test").exists());
}

#[tokio::test]
async fn leaf_changes_preserve_branches_and_pagination_order() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let root = stores
        .entries
        .append(EntryKind::UserMessage, "{}", TimestampMs(1))
        .await
        .unwrap();
    let old = stores
        .entries
        .append(EntryKind::AssistantMessage, "{}", TimestampMs(2))
        .await
        .unwrap();
    stores
        .entries
        .set_active_leaf(Some(root.ordinal), TimestampMs(3))
        .await
        .unwrap();
    let new = stores
        .entries
        .append(EntryKind::AssistantMessage, "{}", TimestampMs(4))
        .await
        .unwrap();
    assert_eq!(new.parent, Some(root.ordinal));
    assert!(new.ordinal > old.ordinal);
    drop(stores);
    let stores = fixture.stores().await;
    assert_eq!(
        stores.entries.active_leaf().await.unwrap(),
        Some(new.ordinal)
    );
    assert_eq!(
        stores.entries.entry(old.ordinal).await.unwrap(),
        Some(old.clone())
    );
    assert_eq!(
        stores.entries.entries_after(None, page(1)).await.unwrap(),
        vec![root.clone()]
    );
    assert_eq!(
        stores
            .entries
            .entries_after(Some(root.ordinal), page(1))
            .await
            .unwrap(),
        vec![old.clone()]
    );
    assert_eq!(
        stores
            .entries
            .entries_after(Some(old.ordinal), page(1))
            .await
            .unwrap(),
        vec![new.clone()]
    );
    assert!(
        stores
            .entries
            .entries_after(Some(new.ordinal), page(1))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        stores
            .entries
            .set_active_leaf(Some(EntryOrdinal(999)), TimestampMs(5))
            .await,
        Err(EntryTreeError::UnknownEntry {
            ordinal: EntryOrdinal(999)
        })
    ));
    assert_eq!(
        stores.entries.active_leaf().await.unwrap(),
        Some(new.ordinal)
    );
    stores
        .entries
        .set_active_leaf(None, TimestampMs(6))
        .await
        .unwrap();
    assert_eq!(
        stores
            .entries
            .append(EntryKind::UserMessage, "{}", TimestampMs(7))
            .await
            .unwrap()
            .parent,
        None
    );
}

#[tokio::test]
async fn admissions_remain_ordered_and_delivery_cannot_be_repeated() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let first = stores.inputs.admit("{}", TimestampMs(10)).await.unwrap();
    let second = stores.inputs.admit("{}", TimestampMs(10)).await.unwrap();
    drop(stores);
    let stores = fixture.stores().await;
    assert_eq!(
        stores
            .inputs
            .pending_inputs_after(None, page(1))
            .await
            .unwrap(),
        vec![first.clone()]
    );
    assert_eq!(
        stores
            .inputs
            .pending_inputs_after(Some(first.sequence), page(1))
            .await
            .unwrap(),
        vec![second.clone()]
    );
    assert!(matches!(
        stores
            .inputs
            .deliver(first.sequence, EntryOrdinal(999), TimestampMs(11))
            .await,
        Err(InputAdmissionError::UnknownEntry {
            ordinal: EntryOrdinal(999)
        })
    ));
    assert_eq!(
        stores.inputs.input(first.sequence).await.unwrap(),
        Some(first.clone())
    );
    let entry = stores
        .entries
        .append(EntryKind::UserMessage, "{}", TimestampMs(12))
        .await
        .unwrap();
    for input in [first, second] {
        stores
            .inputs
            .deliver(input.sequence, entry.ordinal, TimestampMs(13))
            .await
            .unwrap();
        assert!(matches!(
            stores
                .inputs
                .deliver(input.sequence, entry.ordinal, TimestampMs(14))
                .await,
            Err(InputAdmissionError::InputNotPending { sequence }) if sequence == input.sequence
        ));
    }
    assert!(
        stores
            .inputs
            .pending_inputs_after(None, page(10))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        stores
            .inputs
            .input(AdmissionSeq(999))
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn fresh_databases_initialize_and_reopening_is_idempotent() {
    let fixture = Fixture::new();
    assert!(!fixture.path().exists());
    let stores = fixture.stores().await;
    let entry = stores
        .entries
        .append(EntryKind::UserMessage, "{}", TimestampMs(5))
        .await
        .unwrap();
    drop(stores);
    assert!(fixture.path().exists());
    for _ in 0..3 {
        assert_eq!(
            fixture
                .stores()
                .await
                .entries
                .entry(entry.ordinal)
                .await
                .unwrap(),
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
    let stores = fixture.stores().await;
    stores
        .entries
        .append(EntryKind::UserMessage, "{}", TimestampMs(1))
        .await
        .unwrap();
    drop(stores);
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
        bootstrap::open_session(
            &fixture.directory(),
            &SessionId::new("test").unwrap(),
            TimestampMs(0)
        )
        .await,
        Err(SessionError::Database(_))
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
    let stores = fixture.stores().await;
    let before = stores.entries.active_leaf().await.unwrap();
    {
        let raw = fixture.raw().await;
        raw.execute(
            "CREATE TRIGGER reject_leaf BEFORE UPDATE ON transcript_branch \
             BEGIN SELECT RAISE(ABORT, 'injected failure'); END",
            (),
        )
        .await
        .unwrap();
    }
    assert!(
        stores
            .entries
            .append(EntryKind::UserMessage, "{}", TimestampMs(200))
            .await
            .is_err()
    );
    assert_eq!(stores.entries.active_leaf().await.unwrap(), before);
    assert!(
        stores
            .entries
            .entries_after(None, page(10))
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn enum_domains_payloads_and_references_are_enforced() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let entry = stores
        .entries
        .append(EntryKind::UserMessage, "{}", TimestampMs(1))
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
        stores
            .entries
            .append(EntryKind::UserMessage, "not json", TimestampMs(2))
            .await,
        Err(EntryTreeError::Database(DatabaseError::InvalidPayload))
    ));
    assert!(matches!(
        stores.inputs.admit("not json", TimestampMs(2)).await,
        Err(InputAdmissionError::Database(DatabaseError::InvalidPayload))
    ));
    assert!(matches!(
        stores
            .entries
            .set_active_leaf(Some(EntryOrdinal(999)), TimestampMs(3))
            .await,
        Err(EntryTreeError::UnknownEntry {
            ordinal: EntryOrdinal(999)
        })
    ));
    let input = stores.inputs.admit("{}", TimestampMs(4)).await.unwrap();
    assert!(matches!(
        stores
            .inputs
            .deliver(input.sequence, EntryOrdinal(999), TimestampMs(5))
            .await,
        Err(InputAdmissionError::UnknownEntry { .. })
    ));
    assert!(matches!(
        stores
            .contexts
            .start(EntryOrdinal(999), ContextReason::Creation, TimestampMs(6))
            .await,
        Err(LiveContextError::UnknownEntry { .. })
    ));
    let context = stores
        .contexts
        .start(entry.ordinal, ContextReason::Creation, TimestampMs(8))
        .await
        .unwrap();
    stores
        .contexts
        .complete(context.sequence, TimestampMs(9))
        .await
        .unwrap();
    assert!(matches!(
        stores
            .contexts
            .complete(context.sequence, TimestampMs(10))
            .await,
        Err(LiveContextError::ContextNotOpen { sequence }) if sequence == context.sequence
    ));
    assert!(matches!(
        stores
            .contexts
            .complete(ContextSeq(999), TimestampMs(10))
            .await,
        Err(LiveContextError::ContextNotOpen {
            sequence: ContextSeq(999)
        })
    ));
    assert_eq!(
        stores.entries.active_leaf().await.unwrap(),
        Some(entry.ordinal)
    );
}

#[tokio::test]
async fn grants_keep_their_natural_key_unique() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let first = stores
        .grants
        .record(&GrantColumns::path("src/**"), TimestampMs(1))
        .await
        .unwrap();
    let again = stores
        .grants
        .record(&GrantColumns::path("src/**"), TimestampMs(2))
        .await
        .unwrap();
    assert_eq!(first.id, again.id);
    assert_eq!(stores.grants.grants().await.unwrap().len(), 1);
    stores.grants.revoke(first.id).await.unwrap();
    assert!(stores.grants.grants().await.unwrap().is_empty());
}

#[tokio::test]
async fn output_paths_and_ids_are_validated_and_natural_keys_are_unique() {
    for id in ["", "../other", "a/b", "a\\b", ".", "a.db", "é"] {
        assert!(SessionId::new(id).is_err());
    }
    assert!(SessionId::new("x".repeat(129)).is_err());
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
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
            stores
                .outputs
                .record(&OutputFile {
                    path: path.into(),
                    ..output.clone()
                })
                .await,
            Err(OutputFileError::InvalidOutputPath(_))
        ));
    }
    stores.outputs.record(&output).await.unwrap();
    assert!(
        stores
            .outputs
            .record(&OutputFile {
                id: OutputFileId::new("two").unwrap(),
                ..output.clone()
            })
            .await
            .is_err()
    );
    assert!(
        stores
            .outputs
            .record(&OutputFile {
                path: "different.txt".into(),
                ..output.clone()
            })
            .await
            .is_err()
    );
    assert_eq!(
        stores.outputs.output_file(&output.id).await.unwrap(),
        Some(output)
    );
}

#[tokio::test]
async fn project_location_can_change_without_a_workspace_identity_record() {
    let source = Fixture::new();
    let stores = source.stores().await;
    let entry = stores
        .entries
        .append(EntryKind::UserMessage, "{}", TimestampMs(1))
        .await
        .unwrap();
    drop(stores);
    let destination = Fixture::new();
    copy_database(&source.path(), &destination.path());
    assert_eq!(
        destination
            .stores()
            .await
            .entries
            .entry(entry.ordinal)
            .await
            .unwrap(),
        Some(entry)
    );
    copy_database(
        &destination.path(),
        &destination.directory().join("renamed.db"),
    );
    assert!(matches!(
        bootstrap::open_session(
            &destination.directory(),
            &SessionId::new("renamed").unwrap(),
            TimestampMs(0)
        )
        .await,
        Err(SessionError::SessionMismatch { .. })
    ));
}

#[tokio::test]
async fn approval_decisions_reference_their_call_entry() {
    let fixture = Fixture::new();
    let stores = fixture.stores().await;
    let entry = stores
        .entries
        .append(EntryKind::ToolCall, "{}", TimestampMs(1))
        .await
        .unwrap();
    let decision = NewApprovalDecision {
        call_entry: entry.ordinal,
        action_kind: "command".into(),
        resource: "ls".into(),
        verdict: "static_allow".into(),
        reason: None,
        outcome: "allowed".into(),
        grant_scope: None,
    };
    let recorded = stores
        .decisions
        .record(&decision, TimestampMs(2))
        .await
        .unwrap();
    assert_eq!(recorded.call_entry, entry.ordinal);
    assert_eq!(stores.decisions.decisions().await.unwrap().len(), 1);
    let unknown = NewApprovalDecision {
        call_entry: EntryOrdinal(999),
        ..decision
    };
    assert!(
        stores
            .decisions
            .record(&unknown, TimestampMs(3))
            .await
            .is_err()
    );
}

fn copy_database(source: &PathBuf, destination: &PathBuf) {
    fs::copy(source, destination).unwrap();
    let source_wal = PathBuf::from(format!("{}-wal", source.display()));
    if source_wal.exists() {
        fs::copy(&source_wal, format!("{}-wal", destination.display())).unwrap();
    }
}
