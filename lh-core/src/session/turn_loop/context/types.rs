use crate::{entry_tree::EntryOrdinal, store::TimestampMs};

use super::reason::ContextReason;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LiveContext {
    pub start_entry: EntryOrdinal,
    pub reason: ContextReason,
    pub started_at: TimestampMs,
    pub completed_at: Option<TimestampMs>,
}
