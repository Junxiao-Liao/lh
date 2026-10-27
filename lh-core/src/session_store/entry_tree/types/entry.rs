use crate::session_store::TimestampMs;

use super::{kind::EntryKind, ordinal::EntryOrdinal};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageEntry {
    pub ordinal: EntryOrdinal,
    pub parent: Option<EntryOrdinal>,
    pub kind: EntryKind,
    pub payload: String,
    pub created_at: TimestampMs,
}
