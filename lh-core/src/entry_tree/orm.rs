use toasty::Model;
use toasty::schema::Model as _;

use super::types::{EntryKind, EntryOrdinal};
use crate::store::TimestampMs;

#[derive(Debug, Model)]
#[table = "message_entry"]
pub(super) struct MessageEntryRow {
    #[key]
    #[auto]
    pub(super) ordinal: i64,
    #[index]
    pub(super) parent_ordinal: Option<EntryOrdinal>,
    #[index]
    pub(super) kind: EntryKind,
    pub(super) payload: String,
    pub(super) created_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "transcript_branch"]
pub(super) struct BranchRow {
    #[key]
    pub(super) session_id: String,
    pub(super) active_leaf: Option<EntryOrdinal>,
    pub(super) updated_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    MessageEntryRow::register(set);
    BranchRow::register(set);
}
