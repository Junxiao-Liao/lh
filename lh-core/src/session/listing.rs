use crate::store::{SessionId, TimestampMs};

/// A session's picker metadata: enough to list and search sessions without
/// loading their histories. The first-message preview is the first user text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionListing {
    pub id: SessionId,
    pub title: Option<String>,
    pub created_at: TimestampMs,
    pub updated_at: TimestampMs,
    pub first_message: Option<String>,
}