#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

#[cfg(unix)]
#[path = "resilience/closed_terminal.rs"]
mod closed_terminal;
#[path = "resilience/database_opening.rs"]
mod database_opening;
#[path = "resilience/failure_kinds.rs"]
mod failure_kinds;
#[cfg(unix)]
#[path = "resilience/graceful_stop.rs"]
mod graceful_stop;
#[cfg(unix)]
#[path = "resilience/orphan_cleanup.rs"]
mod orphan_cleanup;
#[path = "resilience/partial_stream.rs"]
mod partial_stream;
#[path = "resilience/provider_outage.rs"]
mod provider_outage;
#[path = "resilience/session_locks.rs"]
mod session_locks;
#[path = "resilience/shared_cooldown.rs"]
mod shared_cooldown;
#[path = "resilience/sign_in_renewal.rs"]
mod sign_in_renewal;
