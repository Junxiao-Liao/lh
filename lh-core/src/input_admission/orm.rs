use toasty::Model;
use toasty::schema::Model as _;

use crate::{entry_tree::EntryOrdinal, store::TimestampMs};

#[derive(Debug, Model)]
#[table = "durable_input"]
pub(super) struct DurableInputRow {
    #[key]
    #[auto]
    pub(super) admission_seq: i64,
    pub(super) payload: String,
    pub(super) admitted_at_ms: TimestampMs,
    #[index]
    pub(super) delivered_to: Option<EntryOrdinal>,
    pub(super) delivered_at_ms: Option<TimestampMs>,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    DurableInputRow::register(set);
}
