#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

#[path = "resilience/database_opening.rs"]
mod database_opening;
#[cfg(unix)]
#[path = "resilience/graceful_stop.rs"]
mod graceful_stop;
#[cfg(unix)]
#[path = "resilience/orphan_cleanup.rs"]
mod orphan_cleanup;
#[path = "resilience/partial_stream.rs"]
mod partial_stream;
#[path = "resilience/session_locks.rs"]
mod session_locks;
