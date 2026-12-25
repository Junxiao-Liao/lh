#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "disk_bounds/retention_caches.rs"]
mod retention_caches;
#[path = "disk_bounds/retention_conversations.rs"]
mod retention_conversations;
#[path = "disk_bounds/retention_deep_research.rs"]
mod retention_deep_research;
#[path = "disk_bounds/retention_gc.rs"]
mod retention_gc;
#[path = "disk_bounds/retention_in_use.rs"]
mod retention_in_use;
#[path = "disk_bounds/retention_limits.rs"]
mod retention_limits;
#[path = "disk_bounds/retention_preview.rs"]
mod retention_preview;
#[path = "disk_bounds/session_files.rs"]
mod session_files;
#[path = "disk_bounds/spool_caps.rs"]
mod spool_caps;
#[path = "disk_bounds/wal_checkpoint.rs"]
mod wal_checkpoint;
