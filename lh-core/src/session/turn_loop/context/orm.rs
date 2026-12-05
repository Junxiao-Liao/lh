use toasty::Model;
use toasty::schema::Model as _;

use super::reason::ContextReason;
use crate::{entry_tree::EntryOrdinal, store::TimestampMs};

#[derive(Debug, Model)]
#[table = "live_context"]
pub(super) struct LiveContextRow {
    #[key]
    #[auto]
    pub(super) context_seq: i64,
    pub(super) start_entry: EntryOrdinal,
    pub(super) reason: ContextReason,
    pub(super) started_at_ms: TimestampMs,
    #[index]
    pub(super) completed_at_ms: Option<TimestampMs>,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    LiveContextRow::register(set);
}
