use crate::{session::entry_tree::EntryOrdinal, store::TimestampMs};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewApprovalDecision {
    pub call_entry: EntryOrdinal,
    pub action_kind: String,
    pub resource: String,
    pub verdict: String,
    pub reason: Option<String>,
    pub outcome: String,
    pub grant_scope: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalDecision {
    pub seq: i64,
    pub call_entry: EntryOrdinal,
    pub action_kind: String,
    pub resource: String,
    pub verdict: String,
    pub reason: Option<String>,
    pub outcome: String,
    pub grant_scope: Option<String>,
    pub created_at: TimestampMs,
}
