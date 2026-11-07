mod approval_decisions;
mod entry_tree;
mod error;
mod grants;
mod input_queue;
mod live_contexts;
mod metadata;
mod output_files;
mod schema;
mod strings;
mod types;

pub use approval_decisions::{ApprovalDecision, NewApprovalDecision};
pub use entry_tree::{EntryKind, EntryOrdinal, MessageEntry};
pub use error::StoreError;
pub use grants::{GrantColumns, GrantId, GrantKind, GrantRow};
pub(crate) use grants::{project_insert, project_list, project_revoke};
pub use input_queue::{AdmissionSeq, ClaimedInput, DurableInput, InputState};
pub use live_contexts::{ContextReason, ContextSeq, LiveContext};
pub use metadata::{SessionId, SessionMetadata};
pub use output_files::{ByteCount, OutputFile, OutputFileId};
pub(crate) use schema::project_models;
pub use types::TimestampMs;
pub(crate) use types::valid_id;

use std::{
    num::NonZeroU16,
    path::{Path, PathBuf},
};

use rust_i18n::t;

use self::strings::{
    OPERATION_ADMIT_INPUT, OPERATION_APPEND_ENTRY, OPERATION_CLAIM_PENDING_INPUTS,
    OPERATION_COMPLETE_LIVE_CONTEXT, OPERATION_DELIVER_INPUT, OPERATION_INITIALIZE,
    OPERATION_LIST_APPROVAL_DECISIONS, OPERATION_LIST_GRANTS, OPERATION_OPEN,
    OPERATION_PAGE_ENTRIES, OPERATION_PAGE_PENDING_INPUTS, OPERATION_READ_ENTRY,
    OPERATION_READ_INPUT, OPERATION_READ_LIVE_CONTEXT, OPERATION_READ_METADATA,
    OPERATION_READ_OPEN_LIVE_CONTEXT, OPERATION_READ_OUTPUT_FILE,
    OPERATION_RECORD_APPROVAL_DECISION, OPERATION_RECORD_GRANT, OPERATION_RECORD_OUTPUT_FILE,
    OPERATION_REVOKE_GRANT, OPERATION_SET_ACTIVE_LEAF, OPERATION_SET_TITLE,
    OPERATION_START_LIVE_CONTEXT,
};

pub struct SessionStore {
    db: toasty::Db,
    database: PathBuf,
    id: SessionId,
}

impl SessionStore {
    pub async fn open(
        sessions_directory: &Path,
        id: &SessionId,
        now: TimestampMs,
    ) -> Result<Self, StoreError> {
        let database = sessions_directory.join(format!("{}.db", id.as_str()));
        let mut db = connect(&database)
            .await
            .map_err(failure(&database, t!(OPERATION_OPEN).to_string()))?;
        match schema::SessionMetadataRow::all().exec(&mut db).await {
            Ok(rows) => {
                let Some(row) = rows.into_iter().next() else {
                    return Err(StoreError::UnexpectedSchema { path: database });
                };
                if row.session_id != id.as_str() {
                    return Err(StoreError::SessionMismatch {
                        path: database,
                        expected: id.as_str().into(),
                        found: row.session_id,
                    });
                }
            }
            Err(_) => {
                db.push_schema()
                    .await
                    .map_err(failure(&database, t!(OPERATION_INITIALIZE).to_string()))?;
                toasty::create!(schema::SessionMetadataRow {
                    session_id: id.as_str(),
                    created_at_ms: now,
                    updated_at_ms: now,
                })
                .exec(&mut db)
                .await
                .map_err(failure(&database, t!(OPERATION_INITIALIZE).to_string()))?;
            }
        }
        Ok(Self {
            db,
            database,
            id: id.clone(),
        })
    }

    pub async fn metadata(&self) -> Result<SessionMetadata, StoreError> {
        let mut db = self.db.clone();
        metadata::read(&mut db, self.id.as_str())
            .await
            .map_err(failure(
                &self.database,
                t!(OPERATION_READ_METADATA).to_string(),
            ))
    }

    pub async fn set_title(&mut self, title: &str, now: TimestampMs) -> Result<(), StoreError> {
        if title.is_empty() {
            return Err(StoreError::InvalidTitle);
        }
        metadata::set_title(&mut self.db, self.id.as_str(), title, now)
            .await
            .map_err(failure(&self.database, t!(OPERATION_SET_TITLE).to_string()))
    }

    pub async fn set_active_leaf(
        &mut self,
        leaf: Option<EntryOrdinal>,
        now: TimestampMs,
    ) -> Result<(), StoreError> {
        if let Some(ordinal) = leaf {
            self.ensure_entry(ordinal).await?;
        }
        metadata::set_active_leaf(&mut self.db, self.id.as_str(), leaf, now)
            .await
            .map_err(failure(
                &self.database,
                t!(OPERATION_SET_ACTIVE_LEAF, leaf = format!("{leaf:?}")).to_string(),
            ))
    }

    pub async fn append_entry(
        &mut self,
        kind: EntryKind,
        payload: &str,
        now: TimestampMs,
    ) -> Result<MessageEntry, StoreError> {
        ensure_payload(payload)?;
        entry_tree::append(&mut self.db, &self.id, kind, payload, now)
            .await
            .map_err(failure(
                &self.database,
                t!(OPERATION_APPEND_ENTRY, kind = format!("{kind:?}")).to_string(),
            ))
    }

    pub async fn entry(&self, ordinal: EntryOrdinal) -> Result<Option<MessageEntry>, StoreError> {
        let mut db = self.db.clone();
        entry_tree::read(&mut db, ordinal).await.map_err(failure(
            &self.database,
            t!(OPERATION_READ_ENTRY, ordinal = format!("{ordinal:?}")).to_string(),
        ))
    }

    pub async fn entries_after(
        &self,
        after: Option<EntryOrdinal>,
        limit: NonZeroU16,
    ) -> Result<Vec<MessageEntry>, StoreError> {
        let mut db = self.db.clone();
        entry_tree::page(&mut db, after, limit)
            .await
            .map_err(failure(
                &self.database,
                t!(OPERATION_PAGE_ENTRIES, after = format!("{after:?}")).to_string(),
            ))
    }

    pub async fn admit_input(
        &mut self,
        payload: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, StoreError> {
        ensure_payload(payload)?;
        input_queue::admit(&mut self.db, payload, now)
            .await
            .map_err(failure(
                &self.database,
                t!(OPERATION_ADMIT_INPUT).to_string(),
            ))
    }

    pub async fn deliver_input(
        &mut self,
        sequence: AdmissionSeq,
        entry: EntryOrdinal,
        now: TimestampMs,
    ) -> Result<DurableInput, StoreError> {
        self.ensure_entry(entry).await?;
        input_queue::deliver(&mut self.db, sequence, entry, now)
            .await
            .map_err(failure(
                &self.database,
                t!(
                    OPERATION_DELIVER_INPUT,
                    sequence = format!("{sequence:?}"),
                    entry = format!("{entry:?}")
                )
                .to_string(),
            ))?
            .ok_or(StoreError::InputNotPending { sequence })
    }

    pub async fn input(&self, sequence: AdmissionSeq) -> Result<Option<DurableInput>, StoreError> {
        let mut db = self.db.clone();
        input_queue::read(&mut db, sequence).await.map_err(failure(
            &self.database,
            t!(OPERATION_READ_INPUT, sequence = format!("{sequence:?}")).to_string(),
        ))
    }

    pub async fn pending_inputs_after(
        &self,
        after: Option<AdmissionSeq>,
        limit: NonZeroU16,
    ) -> Result<Vec<DurableInput>, StoreError> {
        let mut db = self.db.clone();
        input_queue::pending(&mut db, after, limit)
            .await
            .map_err(failure(
                &self.database,
                t!(OPERATION_PAGE_PENDING_INPUTS, after = format!("{after:?}")).to_string(),
            ))
    }

    pub async fn claim_pending_inputs(
        &mut self,
        now: TimestampMs,
    ) -> Result<Vec<ClaimedInput>, StoreError> {
        input_queue::claim(&mut self.db, self.id.as_str(), now)
            .await
            .map_err(failure(
                &self.database,
                t!(OPERATION_CLAIM_PENDING_INPUTS).to_string(),
            ))
    }

    pub async fn start_live_context(
        &mut self,
        entry: EntryOrdinal,
        reason: ContextReason,
        now: TimestampMs,
    ) -> Result<LiveContext, StoreError> {
        self.ensure_entry(entry).await?;
        live_contexts::start(&mut self.db, entry, reason, now)
            .await
            .map_err(failure(
                &self.database,
                t!(
                    OPERATION_START_LIVE_CONTEXT,
                    reason = format!("{reason:?}"),
                    entry = format!("{entry:?}")
                )
                .to_string(),
            ))
    }

    pub async fn complete_live_context(
        &mut self,
        sequence: ContextSeq,
        now: TimestampMs,
    ) -> Result<LiveContext, StoreError> {
        live_contexts::complete(&mut self.db, sequence, now)
            .await
            .map_err(failure(
                &self.database,
                t!(
                    OPERATION_COMPLETE_LIVE_CONTEXT,
                    sequence = format!("{sequence:?}")
                )
                .to_string(),
            ))?
            .ok_or(StoreError::ContextNotOpen { sequence })
    }

    pub async fn live_context(
        &self,
        sequence: ContextSeq,
    ) -> Result<Option<LiveContext>, StoreError> {
        let mut db = self.db.clone();
        live_contexts::read(&mut db, sequence)
            .await
            .map_err(failure(
                &self.database,
                t!(
                    OPERATION_READ_LIVE_CONTEXT,
                    sequence = format!("{sequence:?}")
                )
                .to_string(),
            ))
    }

    pub async fn open_live_context(&self) -> Result<Option<LiveContext>, StoreError> {
        let mut db = self.db.clone();
        live_contexts::open(&mut db).await.map_err(failure(
            &self.database,
            t!(OPERATION_READ_OPEN_LIVE_CONTEXT).to_string(),
        ))
    }

    pub async fn record_output_file(&mut self, output: &OutputFile) -> Result<(), StoreError> {
        output_files::validate_path(&output.path)?;
        output_files::record(&mut self.db, output)
            .await
            .map_err(failure(
                &self.database,
                t!(
                    OPERATION_RECORD_OUTPUT_FILE,
                    id = format!("{:?}", output.id)
                )
                .to_string(),
            ))
    }

    pub async fn output_file(&self, id: &OutputFileId) -> Result<Option<OutputFile>, StoreError> {
        let mut db = self.db.clone();
        output_files::read(&mut db, id).await.map_err(failure(
            &self.database,
            t!(OPERATION_READ_OUTPUT_FILE, id = format!("{id:?}")).to_string(),
        ))
    }

    pub async fn record_grant(
        &mut self,
        columns: &GrantColumns,
        now: TimestampMs,
    ) -> Result<GrantRow, StoreError> {
        grants::insert(&mut self.db, columns, now)
            .await
            .map_err(failure(
                &self.database,
                t!(OPERATION_RECORD_GRANT, kind = columns.kind.as_str()).to_string(),
            ))
    }

    pub async fn grants(&self) -> Result<Vec<GrantRow>, StoreError> {
        let mut db = self.db.clone();
        grants::list(&mut db).await.map_err(failure(
            &self.database,
            t!(OPERATION_LIST_GRANTS).to_string(),
        ))
    }

    pub async fn revoke_grant(&mut self, id: GrantId) -> Result<(), StoreError> {
        grants::revoke(&mut self.db, id).await.map_err(failure(
            &self.database,
            t!(OPERATION_REVOKE_GRANT, id = format!("{id:?}")).to_string(),
        ))
    }

    pub async fn record_approval_decision(
        &mut self,
        decision: &NewApprovalDecision,
        now: TimestampMs,
    ) -> Result<ApprovalDecision, StoreError> {
        self.ensure_entry(decision.call_entry).await?;
        approval_decisions::insert(&mut self.db, decision, now)
            .await
            .map_err(failure(
                &self.database,
                t!(OPERATION_RECORD_APPROVAL_DECISION).to_string(),
            ))
    }

    async fn ensure_entry(&mut self, ordinal: EntryOrdinal) -> Result<(), StoreError> {
        let exists = entry_tree::exists(&mut self.db, ordinal)
            .await
            .map_err(failure(
                &self.database,
                t!(OPERATION_READ_ENTRY, ordinal = format!("{ordinal:?}")).to_string(),
            ))?;
        if exists {
            Ok(())
        } else {
            Err(StoreError::UnknownEntry { ordinal })
        }
    }

    pub async fn approval_decisions(&self) -> Result<Vec<ApprovalDecision>, StoreError> {
        let mut db = self.db.clone();
        approval_decisions::list(&mut db).await.map_err(failure(
            &self.database,
            t!(OPERATION_LIST_APPROVAL_DECISIONS).to_string(),
        ))
    }
}

fn ensure_payload(payload: &str) -> Result<(), StoreError> {
    match serde_json::from_str::<serde_json::Value>(payload) {
        Ok(_) => Ok(()),
        Err(_) => Err(StoreError::InvalidPayload),
    }
}

pub(crate) async fn initialize_project_database(db: &mut toasty::Db) -> toasty::Result<()> {
    if schema::ProjectGrantRow::all().exec(db).await.is_err() {
        db.push_schema().await?;
    }
    Ok(())
}

async fn connect(database: &Path) -> toasty::Result<toasty::Db> {
    toasty::Db::builder()
        .models(schema::session_models())
        .build(toasty_driver_turso::Turso::file(database))
        .await
}

fn failure(path: &Path, operation: impl Into<String>) -> impl Fn(toasty::Error) -> StoreError {
    let path = path.to_path_buf();
    let operation = operation.into();
    move |source| StoreError::Database {
        path: path.clone(),
        operation: operation.clone(),
        source,
    }
}
