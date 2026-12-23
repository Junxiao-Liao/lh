use crate::{entry_tree::EntryOrdinal, store::TimestampMs};

use super::{reason::ContextReason, sequence::ContextSeq};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LiveContext {
    pub sequence: ContextSeq,
    pub start_entry: EntryOrdinal,
    pub reason: ContextReason,
    pub started_at: TimestampMs,
    pub completed_at: Option<TimestampMs>,
}
