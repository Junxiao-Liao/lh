use crate::store::{SessionId, TimestampMs};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionListing {
    pub id: SessionId,
    pub title: Option<String>,
    pub created_at: TimestampMs,
    pub updated_at: TimestampMs,
    pub first_message: Option<String>,
    pub message_count: u64,
}
