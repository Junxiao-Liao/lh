mod entry_tree;
mod error;
mod input_queue;
mod live_contexts;
mod metadata;
mod output_files;
mod schema;

pub use entry_tree::{EntryKind, EntryOrdinal, MessageEntry};
pub use error::StoreError;
pub use input_queue::{AdmissionSeq, ClaimedInput, DurableInput, InputState};
pub use live_contexts::{ContextReason, ContextSeq, LiveContext};
pub use metadata::{SessionId, SessionMetadata};
pub use output_files::{ByteCount, OutputFile, OutputFileId};

use std::{
    num::NonZeroU16,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{
    Connection, Error as SqlError,
    types::{FromSql, FromSqlResult, ToSql, ToSqlOutput, ValueRef},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TimestampMs(pub i64);

impl FromSql for TimestampMs {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        i64::column_result(value).map(Self)
    }
}

impl ToSql for TimestampMs {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        self.0.to_sql()
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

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
        let mut connection =
            Connection::open(&database).map_err(failure(&database, "open session"))?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(failure(&database, "configure connection"))?;
        connection
            .pragma_update(None, "foreign_keys", true)
            .map_err(failure(&database, "configure connection"))?;
        match schema::ensure(&mut connection, id, now)
            .map_err(failure(&database, "initialize session"))?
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
            .map_err(failure(&database, "configure journal"))?;
        connection
            .pragma_update(None, "synchronous", "FULL")
            .map_err(failure(&database, "configure journal"))?;
        Ok(Self {
            connection,
            database,
        })
    }

    pub fn metadata(&self) -> Result<SessionMetadata, StoreError> {
        metadata::read(&self.connection).map_err(failure(&self.database, "read metadata"))
    }

    pub fn set_title(&mut self, title: &str, now: TimestampMs) -> Result<(), StoreError> {
        if title.is_empty() {
            return Err(StoreError::InvalidTitle);
        }
        metadata::set_title(&self.connection, title, now)
            .map_err(failure(&self.database, "set title"))
    }

    pub fn set_active_leaf(
        &mut self,
        leaf: Option<EntryOrdinal>,
        now: TimestampMs,
    ) -> Result<(), StoreError> {
        metadata::set_active_leaf(&self.connection, leaf, now)
            .map_err(failure(&self.database, format!("set active leaf {leaf:?}")))
    }

    pub fn append_entry(
        &mut self,
        kind: EntryKind,
        payload: &str,
        now: TimestampMs,
    ) -> Result<MessageEntry, StoreError> {
        entry_tree::append(&mut self.connection, kind, payload, now)
            .map_err(failure(&self.database, format!("append {kind:?} entry")))
    }

    pub fn entry(&self, ordinal: EntryOrdinal) -> Result<Option<MessageEntry>, StoreError> {
        entry_tree::read(&self.connection, ordinal)
            .map_err(failure(&self.database, format!("read entry {ordinal:?}")))
    }

    pub fn entries_after(
        &self,
        after: Option<EntryOrdinal>,
        limit: NonZeroU16,
    ) -> Result<Vec<MessageEntry>, StoreError> {
        entry_tree::page(&self.connection, after, limit).map_err(failure(
            &self.database,
            format!("page entries after {after:?}"),
        ))
    }

    pub fn admit_input(
        &mut self,
        payload: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, StoreError> {
        input_queue::admit(&self.connection, payload, now)
            .map_err(failure(&self.database, "admit input"))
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
                format!("deliver admitted input {sequence:?} to entry {entry:?}"),
            ))?
            .ok_or(StoreError::InputNotPending { sequence })
    }

    pub fn input(&self, sequence: AdmissionSeq) -> Result<Option<DurableInput>, StoreError> {
        input_queue::read(&self.connection, sequence).map_err(failure(
            &self.database,
            format!("read admitted input {sequence:?}"),
        ))
    }

    pub fn pending_inputs_after(
        &self,
        after: Option<AdmissionSeq>,
        limit: NonZeroU16,
    ) -> Result<Vec<DurableInput>, StoreError> {
        input_queue::pending(&self.connection, after, limit).map_err(failure(
            &self.database,
            format!("page pending inputs after {after:?}"),
        ))
    }

    pub fn claim_pending_inputs(
        &mut self,
        now: TimestampMs,
    ) -> Result<Vec<ClaimedInput>, StoreError> {
        input_queue::claim(&mut self.connection, now)
            .map_err(failure(&self.database, "claim pending inputs"))
    }

    pub fn start_live_context(
        &mut self,
        entry: EntryOrdinal,
        reason: ContextReason,
        now: TimestampMs,
    ) -> Result<LiveContext, StoreError> {
        live_contexts::start(&self.connection, entry, reason, now).map_err(failure(
            &self.database,
            format!("start {reason:?} live context at entry {entry:?}"),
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
                format!("complete live context {sequence:?}"),
            ))?
            .ok_or(StoreError::ContextNotOpen { sequence })
    }

    pub fn live_context(&self, sequence: ContextSeq) -> Result<Option<LiveContext>, StoreError> {
        live_contexts::read(&self.connection, sequence).map_err(failure(
            &self.database,
            format!("read live context {sequence:?}"),
        ))
    }

    pub fn open_live_context(&self) -> Result<Option<LiveContext>, StoreError> {
        live_contexts::open(&self.connection)
            .map_err(failure(&self.database, "read open live context"))
    }

    pub fn record_output_file(&mut self, output: &OutputFile) -> Result<(), StoreError> {
        output_files::validate_path(&output.path)?;
        output_files::record(&self.connection, output).map_err(failure(
            &self.database,
            format!("record output file {:?}", output.id),
        ))
    }

    pub fn output_file(&self, id: &OutputFileId) -> Result<Option<OutputFile>, StoreError> {
        output_files::read(&self.connection, id)
            .map_err(failure(&self.database, format!("read output file {id:?}")))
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
