pub(crate) mod bounded_spool;
mod connect;
mod copy_for_reading;
mod error;
mod lazy_database;
pub(crate) mod lease;
mod lock_file;
pub(crate) mod maintenance;
mod schema_version;
mod session_database;
mod strings;
mod types;
mod validation;

pub(crate) use bounded_spool::write_bounded_file;
pub use bounded_spool::{BoundedSpool, BoundedWriteSummary, MAX_SAVED_OUTPUT_BYTES, SpoolCap};

pub(crate) use connect::{
    SQLITE_INCREMENTAL_VACUUM_PAGES, begin_write_tx, checkpoint_wal_truncate, connect,
    connect_existing_raw, failure, incremental_vacuum,
};
pub use copy_for_reading::copy_database_in_use;
pub(crate) use copy_for_reading::{ReadableDatabase, connect_for_reading};
pub use error::DatabaseError;
pub(crate) use lazy_database::LazyDatabase;
pub(crate) use lock_file::LockFile;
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
    read_user_version,
};
pub use session_database::SessionDatabase;
pub(crate) use session_database::SessionDatabaseShared;
pub use types::{SessionId, TimestampMs};
pub(crate) use validation::{ensure_payload, valid_id};
