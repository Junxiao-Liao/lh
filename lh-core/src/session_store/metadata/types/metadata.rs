use crate::session_store::{EntryOrdinal, TimestampMs};

use super::id::SessionId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionMetadata {
    pub id: SessionId,
    pub title: Option<String>,
    pub active_leaf: Option<EntryOrdinal>,
    pub created_at: TimestampMs,
    pub updated_at: TimestampMs,
}
