//! Config-declared external harness agents: the entry vocabulary and keys,
//! the ACP client runner and the pure permission/report mappings.

pub mod entry;
pub mod keys;
mod client;
mod permission_mapping;
mod report_projection;
pub(super) mod strings;
mod turn;

pub use client::{ExternalTurnOutput, ExternalTurnRequest, run_turn};
pub use entry::{ExternalEntry, external_entries, external_entry, has_external_keys};
pub use keys::{EXTERNAL_PREFIX, SubagentsBackendKey};