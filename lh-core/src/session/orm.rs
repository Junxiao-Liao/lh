use toasty::Model;
use toasty::schema::Model as _;

use crate::{session_events::RequestKind, store::TimestampMs};

#[derive(Debug, Model)]
#[table = "session_metadata"]
pub(super) struct SessionMetadataRow {
    #[key]
    pub(super) session_id: String,
    pub(super) title: Option<String>,
    pub(super) model: Option<String>,
    pub(super) parent_session_id: Option<String>,
    pub(super) created_at_ms: TimestampMs,
    pub(super) updated_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "request_usage"]
pub(super) struct RequestUsageRow {
    #[key]
    #[auto]
    pub(super) usage_seq: i64,
    #[index]
    pub(super) kind: RequestKind,
    pub(super) model: String,
    pub(super) leaf_ordinal: Option<i64>,
    pub(super) uncached_input: Option<i64>,
    pub(super) cache_read: Option<i64>,
    pub(super) cache_write: Option<i64>,
    pub(super) output: Option<i64>,
    pub(super) reasoning: Option<i64>,
    pub(super) duration_ms: i64,
    pub(super) created_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    SessionMetadataRow::register(set);
    RequestUsageRow::register(set);
}
