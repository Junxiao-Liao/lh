use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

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
