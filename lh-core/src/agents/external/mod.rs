pub mod entry;
pub mod keys;
mod client;
mod permission_mapping;
mod report_projection;
pub(super) mod strings;
mod turn;

pub use client::{ExternalTurnRequest, run_turn};
pub use entry::{ExternalEntry, all_external_entries, external_entry};
pub use keys::{EXTERNAL_PREFIX, SubagentsBackendKey};