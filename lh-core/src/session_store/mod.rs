mod entries;
mod error;
mod inputs;
mod live_contexts;
mod metadata;
mod output_files;
mod records;
mod schema;

pub use error::StoreError;
pub use records::*;

use std::{
    num::NonZeroU16,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::Connection;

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
            Connection::open(&database).map_err(error::failure(&database, "open session"))?;
        error::run(
            &mut connection,
            &database,
            "configure connection",
            |connection| {
                connection.busy_timeout(Duration::from_secs(5))?;
                connection.pragma_update(None, "foreign_keys", true)
            },
        )?;
        schema::ensure(&mut connection, &database, id, now)?;
        error::run(
            &mut connection,
            &database,
            "configure journal",
            |connection| {
                connection.pragma_update(None, "journal_mode", "WAL")?;
                connection.pragma_update(None, "synchronous", "FULL")
            },
        )?;
        Ok(Self {
            connection,
            database,
        })
    }

    pub fn metadata(&self) -> Result<SessionMetadata, StoreError> {
        metadata::read(&self.connection, &self.database)
    }

    pub fn set_title(&mut self, title: &str, now: TimestampMs) -> Result<(), StoreError> {
        metadata::set_title(&self.connection, &self.database, title, now)
    }

    pub fn set_active_leaf(
        &mut self,
        leaf: Option<EntryOrdinal>,
        now: TimestampMs,
    ) -> Result<(), StoreError> {
        metadata::set_active_leaf(&self.connection, &self.database, leaf, now)
    }

    pub fn append_entry(
        &mut self,
        kind: EntryKind,
        payload: &str,
        now: TimestampMs,
    ) -> Result<MessageEntry, StoreError> {
        entries::append(&mut self.connection, &self.database, kind, payload, now)
    }

    pub fn entry(&self, ordinal: EntryOrdinal) -> Result<Option<MessageEntry>, StoreError> {
        entries::read(&self.connection, &self.database, ordinal)
    }

    pub fn entries_after(
        &self,
        after: Option<EntryOrdinal>,
        limit: NonZeroU16,
    ) -> Result<Vec<MessageEntry>, StoreError> {
        entries::page(&self.connection, &self.database, after, limit)
    }

    pub fn admit_input(
        &mut self,
        payload: &str,
        now: TimestampMs,
    ) -> Result<DurableInput, StoreError> {
        inputs::admit(&self.connection, &self.database, payload, now)
    }

    pub fn deliver_input(
        &mut self,
        sequence: AdmissionSeq,
        entry: EntryOrdinal,
        now: TimestampMs,
    ) -> Result<DurableInput, StoreError> {
        inputs::deliver(&self.connection, &self.database, sequence, entry, now)
    }

    pub fn input(&self, sequence: AdmissionSeq) -> Result<Option<DurableInput>, StoreError> {
        inputs::read(&self.connection, &self.database, sequence)
    }

    pub fn pending_inputs_after(
        &self,
        after: Option<AdmissionSeq>,
        limit: NonZeroU16,
    ) -> Result<Vec<DurableInput>, StoreError> {
        inputs::pending(&self.connection, &self.database, after, limit)
    }

    pub fn start_live_context(
        &mut self,
        entry: EntryOrdinal,
        reason: ContextReason,
        now: TimestampMs,
    ) -> Result<LiveContext, StoreError> {
        live_contexts::start(&self.connection, &self.database, entry, reason, now)
    }

    pub fn complete_live_context(
        &mut self,
        sequence: ContextSeq,
        now: TimestampMs,
    ) -> Result<LiveContext, StoreError> {
        live_contexts::complete(&self.connection, &self.database, sequence, now)
    }

    pub fn live_context(&self, sequence: ContextSeq) -> Result<Option<LiveContext>, StoreError> {
        live_contexts::read(&self.connection, &self.database, sequence)
    }

    pub fn record_output_file(&mut self, output: &OutputFile) -> Result<(), StoreError> {
        output_files::record(&self.connection, &self.database, output)
    }

    pub fn output_file(&self, id: &OutputFileId) -> Result<Option<OutputFile>, StoreError> {
        output_files::read(&self.connection, &self.database, id)
    }
}
