use super::{EntryKind, EntryOrdinal};
use crate::store::TimestampMs;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageEntry {
    pub ordinal: EntryOrdinal,
    pub parent: Option<EntryOrdinal>,
    pub kind: EntryKind,
    pub payload: String,
    pub created_at: TimestampMs,
}
