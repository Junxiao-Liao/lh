pub(crate) mod bounded_spool;
mod connect;
mod database_use_lock;
mod error;
mod lazy_database;
pub(crate) mod lease;
pub(crate) mod maintenance;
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

pub(crate) use connect::{
    SQLITE_INCREMENTAL_VACUUM_PAGES, begin_write_tx, checkpoint_wal_truncate, connect,
    connect_existing_raw, failure, incremental_vacuum,
};
pub(crate) use database_use_lock::DatabaseUseLock;
pub use error::DatabaseError;
pub(crate) use lazy_database::LazyDatabase;
#[cfg(feature = "sandbox")]
pub(crate) use maintenance::ACTIVE_SANDBOXES_DIRECTORY;
pub use maintenance::{
    CacheStorageStatus, DEFAULT_MAX_DEEP_RESEARCH_RUNS_PER_PROJECT, DEFAULT_MAX_PROJECT_BYTES,
    DEFAULT_MAX_SESSION_AGE_DAYS, DEFAULT_MAX_SESSIONS_PER_PROJECT, GC_INTERVAL_MS, ProjectLimits,
    ProjectStorageStatus, PruneOptions, PruneReport, StoragePolicy, StorageStatus, StoredProject,
    maybe_run_throttled_gc, prune_project, prune_storage, storage_status, stored_projects,
};
pub(crate) use schema_version::{
    DbSchemaKind, SCHEMA_VERSION, ensure_initial_schema_tables, ensure_schema_version,
    read_user_version,
};
pub use session_database::SessionDatabase;
pub(crate) use session_database::SessionDatabaseShared;
pub use types::{SessionId, TimestampMs};
pub(crate) use validation::{ensure_payload, valid_id};
