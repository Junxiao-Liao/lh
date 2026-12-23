pub(crate) mod bounded_spool;
mod connect;
mod error;
mod lazy_database;
pub(crate) mod lease;
mod schema_version;
mod session_database;
mod strings;
mod types;
mod validation;

pub use bounded_spool::{
    BASH_ROLLING_TAIL_BYTES, BoundedSpool, BoundedWriteSummary, DEFAULT_EXTERNAL_SPOOL_BYTES,
    MAX_BASH_SPOOL_BYTES, MAX_EXTERNAL_SPOOL_BYTES, MAX_PASSAGE_BYTES, MAX_RUN_PASSAGES_BYTES,
    MAX_SESSION_SPOOL_BYTES, MAX_TOOL_REPORT_SPOOL_BYTES, SpoolCap, enforce_directory_budget,
    write_bounded_file,
};

pub(crate) use connect::{begin_write_tx, checkpoint_wal_truncate, connect, failure};
pub use error::DatabaseError;
pub(crate) use lazy_database::LazyDatabase;
pub(crate) use schema_version::{
    DbSchemaKind, SCHEMA_VERSION, ensure_initial_schema_tables, ensure_schema_version,
    read_user_version,
};
pub use session_database::SessionDatabase;
pub(crate) use session_database::SessionDatabaseShared;
pub use types::{SessionId, TimestampMs};
pub(crate) use validation::{ensure_payload, valid_id};
