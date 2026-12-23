#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "disk_bounds/retention_gc.rs"]
mod retention_gc;
#[path = "disk_bounds/spool_caps.rs"]
mod spool_caps;
#[path = "disk_bounds/wal_checkpoint.rs"]
mod wal_checkpoint;
