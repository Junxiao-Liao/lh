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
pub use input_queue::{AdmissionSeq, ClaimedInput, DurableInput, InputState};
pub use live_contexts::{ContextReason, ContextSeq, LiveContext};
pub use metadata::{SessionId, SessionMetadata};
pub use output_files::{ByteCount, OutputFile, OutputFileId};
pub use types::TimestampMs;
pub(crate) use types::valid_id;

use std::{
    num::NonZeroU16,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, Error as SqlError};
use rust_i18n::t;

use self::strings::{
    OPERATION_ADMIT_INPUT, OPERATION_APPEND_ENTRY, OPERATION_CLAIM_PENDING_INPUTS,
    OPERATION_COMPLETE_LIVE_CONTEXT, OPERATION_CONFIGURE_CONNECTION, OPERATION_CONFIGURE_JOURNAL,
    OPERATION_DELIVER_INPUT, OPERATION_INITIALIZE, OPERATION_LIST_APPROVAL_DECISIONS,
    OPERATION_LIST_GRANTS, OPERATION_OPEN, OPERATION_PAGE_ENTRIES, OPERATION_PAGE_PENDING_INPUTS,
    OPERATION_READ_ENTRY, OPERATION_READ_INPUT, OPERATION_READ_LIVE_CONTEXT,
    OPERATION_READ_METADATA, OPERATION_READ_OPEN_LIVE_CONTEXT, OPERATION_READ_OUTPUT_FILE,
    OPERATION_RECORD_APPROVAL_DECISION, OPERATION_RECORD_GRANT, OPERATION_RECORD_OUTPUT_FILE,
    OPERATION_REVOKE_GRANT, OPERATION_SET_ACTIVE_LEAF, OPERATION_SET_TITLE,
    OPERATION_START_LIVE_CONTEXT,
};

pub struct SessionStore {
    connection: Connection,
    database: PathBuf,
}

impl SessionStore {
    pub fn open(
        sessions_directory: &Path,
        id: &SessionId,
        now: TimestampMs,
    ) -> Result<Self, StoreError> {
        let database = sessions_directory.join(format!("{}.db", id.as_str()));
        let mut connection = Connection::open(&database)
            .map_err(failure(&database, t!(OPERATION_OPEN).to_string()))?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(failure(
                &database,
                t!(OPERATION_CONFIGURE_CONNECTION).to_string(),
            ))?;
        connection
            .pragma_update(None, "foreign_keys", true)
            .map_err(failure(
                &database,
                t!(OPERATION_CONFIGURE_CONNECTION).to_string(),
            ))?;
        match schema::ensure(&mut connection, id, now)
            .map_err(failure(&database, t!(OPERATION_INITIALIZE).to_string()))?
        {
            schema::Recognition::Foreign => {
                return Err(StoreError::UnexpectedSchema {
                    path: database.clone(),
                });
            }
            schema::Recognition::Existing { session_id } if session_id != id.as_str() => {
                return Err(StoreError::SessionMismatch {
                    path: database.clone(),
                    expected: id.as_str().into(),
                    found: session_id,
                });
            }
            _ => {}
        }
        connection
            .pragma_update(None, "journal_mode", "WAL")
            .map_err(failure(
                &database,
                t!(OPERATION_CONFIGURE_JOURNAL).to_string(),
            ))?;
        connection
            .pragma_update(None, "synchronous", "FULL")
            .map_err(failure(
                &database,
                t!(OPERATION_CONFIGURE_JOURNAL).to_string(),
            ))?;
        Ok(Self {
            connection,
            database,
        })
    }

    pub fn metadata(&self) -> Result<SessionMetadata, StoreError> {
        metadata::read(&self.connection).map_err(failure(
            &self.database,
            t!(OPERATION_READ_METADATA).to_string(),
        ))
    }

    pub fn set_title(&mut self, title: &str, now: TimestampMs) -> Result<(), StoreError> {
        if title.is_empty() {
            return Err(StoreError::InvalidTitle);
        }
        metadata::set_title(&self.connection, title, now)
            .map_err(failure(&self.database, t!(OPERATION_SET_TITLE).to_string()))
    }

    pub fn set_active_leaf(
        &mut self,
        leaf: Option<EntryOrdinal>,
        now: TimestampMs,
    ) -> Result<(), StoreError> {
        metadata::set_active_leaf(&self.connection, leaf, now).map_err(failure(
            &self.database,
            t!(OPERATION_SET_ACTIVE_LEAF, leaf = format!("{leaf:?}")).to_string(),
        ))
    }

    pub fn append_entry(
        &mut self,
        kind: EntryKind,
        payload: &str,
        now: TimestampMs,
    ) -> Result<MessageEntry, StoreError> {
        entry_tree::append(&mut self.connection, kind, payload, now).map_err(failure(
            &self.database,
            t!(OPERATION_APPEND_ENTRY, kind = format!("{kind:?}")).to_string(),
        ))
    }

    pub fn entry(&self, ordinal: EntryOrdinal) -> Result<Option<MessageEntry>, StoreError> {
        entry_tree::read(&self.connection, ordinal).map_err(failure(
            &self.database,
            t!(OPERATION_READ_ENTRY, ordinal = format!("{ordinal:?}")).to_string(),
        ))
    }

    pub fn entries_after(
        &self,
        after: Option<EntryOrdinal>,
        limit: NonZeroU16,
    ) -> Result<Vec<MessageEntry>, StoreError> {
        entry_tree::page(&self.connection, after, limit).map_err(failure(
            &self.database,
            t!(OPERATION_PAGE_ENTRIES, after = format!("{after:?}")).to_string(),
        ))
    }

    pub fn admit_input(
        &mut self,
        payload: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, StoreError> {
        input_queue::admit(&self.connection, payload, now).map_err(failure(
            &self.database,
            t!(OPERATION_ADMIT_INPUT).to_string(),
        ))
    }

    pub fn deliver_input(
        &mut self,
        sequence: AdmissionSeq,
        entry: EntryOrdinal,
        now: TimestampMs,
    ) -> Result<DurableInput, StoreError> {
        input_queue::deliver(&self.connection, sequence, entry, now)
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

    pub fn input(&self, sequence: AdmissionSeq) -> Result<Option<DurableInput>, StoreError> {
        input_queue::read(&self.connection, sequence).map_err(failure(
            &self.database,
            t!(OPERATION_READ_INPUT, sequence = format!("{sequence:?}")).to_string(),
        ))
    }

    pub fn pending_inputs_after(
        &self,
        after: Option<AdmissionSeq>,
        limit: NonZeroU16,
    ) -> Result<Vec<DurableInput>, StoreError> {
        input_queue::pending(&self.connection, after, limit).map_err(failure(
            &self.database,
            t!(OPERATION_PAGE_PENDING_INPUTS, after = format!("{after:?}")).to_string(),
        ))
    }

    pub fn claim_pending_inputs(
        &mut self,
        now: TimestampMs,
    ) -> Result<Vec<ClaimedInput>, StoreError> {
        input_queue::claim(&mut self.connection, now).map_err(failure(
            &self.database,
            t!(OPERATION_CLAIM_PENDING_INPUTS).to_string(),
        ))
    }

    pub fn start_live_context(
        &mut self,
        entry: EntryOrdinal,
        reason: ContextReason,
        now: TimestampMs,
    ) -> Result<LiveContext, StoreError> {
        live_contexts::start(&self.connection, entry, reason, now).map_err(failure(
            &self.database,
            t!(
                OPERATION_START_LIVE_CONTEXT,
                reason = format!("{reason:?}"),
                entry = format!("{entry:?}")
            )
            .to_string(),
        ))
    }

    pub fn complete_live_context(
        &mut self,
        sequence: ContextSeq,
        now: TimestampMs,
    ) -> Result<LiveContext, StoreError> {
        live_contexts::complete(&self.connection, sequence, now)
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

    pub fn live_context(&self, sequence: ContextSeq) -> Result<Option<LiveContext>, StoreError> {
        live_contexts::read(&self.connection, sequence).map_err(failure(
            &self.database,
            t!(
                OPERATION_READ_LIVE_CONTEXT,
                sequence = format!("{sequence:?}")
            )
            .to_string(),
        ))
    }

    pub fn open_live_context(&self) -> Result<Option<LiveContext>, StoreError> {
        live_contexts::open(&self.connection).map_err(failure(
            &self.database,
            t!(OPERATION_READ_OPEN_LIVE_CONTEXT).to_string(),
        ))
    }

    pub fn record_output_file(&mut self, output: &OutputFile) -> Result<(), StoreError> {
        output_files::validate_path(&output.path)?;
        output_files::record(&self.connection, output).map_err(failure(
            &self.database,
            t!(
                OPERATION_RECORD_OUTPUT_FILE,
                id = format!("{:?}", output.id)
            )
            .to_string(),
        ))
    }

    pub fn output_file(&self, id: &OutputFileId) -> Result<Option<OutputFile>, StoreError> {
        output_files::read(&self.connection, id).map_err(failure(
            &self.database,
            t!(OPERATION_READ_OUTPUT_FILE, id = format!("{id:?}")).to_string(),
        ))
    }

    pub fn record_grant(
        &mut self,
        columns: &GrantColumns,
        now: TimestampMs,
    ) -> Result<GrantRow, StoreError> {
        grants::insert(&self.connection, columns, now).map_err(failure(
            &self.database,
            t!(OPERATION_RECORD_GRANT, kind = columns.kind.as_str()).to_string(),
        ))
    }

    pub fn grants(&self) -> Result<Vec<GrantRow>, StoreError> {
        grants::list(&self.connection).map_err(failure(
            &self.database,
            t!(OPERATION_LIST_GRANTS).to_string(),
        ))
    }

    pub fn revoke_grant(&mut self, id: GrantId) -> Result<(), StoreError> {
        grants::revoke(&self.connection, id).map_err(failure(
            &self.database,
            t!(OPERATION_REVOKE_GRANT, id = format!("{id:?}")).to_string(),
        ))
    }

    pub fn record_approval_decision(
        &mut self,
        decision: &NewApprovalDecision,
        now: TimestampMs,
    ) -> Result<ApprovalDecision, StoreError> {
        approval_decisions::insert(&self.connection, decision, now).map_err(failure(
            &self.database,
            t!(OPERATION_RECORD_APPROVAL_DECISION).to_string(),
        ))
    }

    pub fn approval_decisions(&self) -> Result<Vec<ApprovalDecision>, StoreError> {
        approval_decisions::list(&self.connection).map_err(failure(
            &self.database,
            t!(OPERATION_LIST_APPROVAL_DECISIONS).to_string(),
        ))
    }
}

fn failure(path: &Path, operation: impl Into<String>) -> impl Fn(SqlError) -> StoreError {
    let path = path.to_path_buf();
    let operation = operation.into();
    move |source| StoreError::Database {
        path: path.clone(),
        operation: operation.clone(),
        source,
    }
}
