pub(crate) mod bounded_spool;
mod connect;
mod connection_thread;
mod driver;
mod error;
mod existing_database;
mod lazy_database;
mod lock_file;
pub(crate) mod maintenance;
mod older_versions;
mod private_file;
mod schema_version;
mod session_database;
mod session_write_timing;
mod strings;
mod types;
mod validation;

pub(crate) use bounded_spool::write_bounded_file;
pub use bounded_spool::{BoundedSpool, BoundedWriteSummary, MAX_SAVED_OUTPUT_BYTES, SpoolCap};

pub(crate) use connect::{
    begin_write_tx, checkpoint_wal_truncate, connect_session_database, failure, open_database,
    open_log_database,
};
pub use error::DatabaseError;
pub(crate) use existing_database::with_existing_database;
pub(crate) use lazy_database::LazyDatabase;
pub(crate) use lock_file::{LockFile, share_lock_before};
#[cfg(feature = "sandbox")]
pub(crate) use maintenance::ACTIVE_SANDBOXES_DIRECTORY;
pub(crate) use maintenance::database_modified_ms;
pub use maintenance::{
    CacheStorageStatus, ProjectLimits, ProjectStorageStatus, PruneOptions, PruneReport,
    ResearchDirectoryUsage, StoragePolicy, StorageStatus, StoredProject, StoredResearchRun,
    StoredResearchRuns, maybe_run_throttled_gc, prune_storage, read_only_research_directories,
    storage_status, stored_projects, stored_research_runs,
};
pub(crate) use schema_version::{
    DbSchemaKind, SCHEMA_VERSION, ensure_initial_schema_tables, ensure_schema_version,
    read_user_version, value_as_i64, value_as_string,
};
pub use session_database::SessionDatabase;
pub(crate) use session_database::SessionDatabaseShared;
pub use types::{SessionId, TimestampMs};
pub(crate) use validation::{ensure_payload, valid_id};
