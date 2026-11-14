use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

/// One-time project trust for a project extension, keyed by name and the hash
/// of its source so editing the code re-prompts. The row lives in the project
/// database; a fresh clone has none and prompts again.
#[derive(Debug, Model)]
#[table = "extension_trust"]
pub(super) struct ExtensionTrustRow {
    #[key]
    pub(super) extension_name: String,
    pub(super) source_hash: String,
    pub(super) trusted_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ExtensionTrustRow::register(set);
}
