use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

#[derive(Debug, Model)]
#[table = "session_metadata"]
pub(super) struct SessionMetadataRow {
    #[key]
    pub(super) session_id: String,
    pub(super) title: Option<String>,
    pub(super) model: Option<String>,
    pub(super) created_at_ms: TimestampMs,
    pub(super) updated_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    SessionMetadataRow::register(set);
}
