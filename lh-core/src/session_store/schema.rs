//! Storage shape: the row models toasty generates the session database from.

#![allow(dead_code)]

use toasty::Model;

use super::{EntryKind, EntryOrdinal, TimestampMs};

#[derive(Debug, Model)]
#[table = "message_entry"]
pub(super) struct MessageEntryRow {
    #[key]
    #[auto]
    pub(super) ordinal: i64,
    pub(super) parent_ordinal: Option<EntryOrdinal>,
    pub(super) kind: EntryKind,
    pub(super) payload: String,
    pub(super) created_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "session_metadata"]
pub(super) struct SessionMetadataRow {
    #[key]
    pub(super) session_id: String,
    pub(super) title: Option<String>,
    pub(super) active_leaf: Option<EntryOrdinal>,
    pub(super) created_at_ms: TimestampMs,
    pub(super) updated_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "durable_input"]
pub(super) struct DurableInputRow {
    #[key]
    #[auto]
    pub(super) admission_seq: i64,
    pub(super) payload: String,
    pub(super) admitted_at_ms: TimestampMs,
    pub(super) delivered_to: Option<EntryOrdinal>,
    pub(super) delivered_at_ms: Option<TimestampMs>,
}

#[derive(Debug, Model)]
#[table = "live_context"]
pub(super) struct LiveContextRow {
    #[key]
    #[auto]
    pub(super) context_seq: i64,
    pub(super) start_entry: EntryOrdinal,
    pub(super) reason: super::ContextReason,
    pub(super) started_at_ms: TimestampMs,
    pub(super) completed_at_ms: Option<TimestampMs>,
}

#[derive(Debug, Model)]
#[table = "output_file"]
pub(super) struct OutputFileRow {
    #[key]
    pub(super) output_file_id: String,
    #[unique]
    pub(super) path: String,
    pub(super) byte_count: i64,
    pub(super) created_at_ms: TimestampMs,
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum GrantKindRow {
    Command,
    #[column(variant = "path")]
    PathScope,
    Egress,
}

#[derive(Debug, Model)]
#[table = "session_grant"]
pub(super) struct SessionGrantRow {
    #[key]
    #[auto]
    pub(super) grant_id: i64,
    pub(super) kind: GrantKindRow,
    pub(super) program: Option<String>,
    pub(super) argument_prefix: Option<String>,
    pub(super) path_scope: Option<String>,
    pub(super) host: Option<String>,
    pub(super) created_at_ms: TimestampMs,
}

#[derive(Debug, Model)]
#[table = "project_grant"]
pub(super) struct ProjectGrantRow {
    #[key]
    #[auto]
    pub(super) grant_id: i64,
    pub(super) kind: GrantKindRow,
    pub(super) program: Option<String>,
    pub(super) argument_prefix: Option<String>,
    pub(super) path_scope: Option<String>,
    pub(super) host: Option<String>,
    pub(super) created_at_ms: TimestampMs,
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum ActionKindRow {
    Command,
    #[column(variant = "path")]
    PathScope,
    Egress,
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum VerdictRow {
    StaticAllow,
    StoredGrant,
    ReviewerAllow,
    ReviewerAsk,
    ReviewerDeny,
    Unavailable,
    Malformed,
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum OutcomeRow {
    Allowed,
    Denied,
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum GrantScopeRow {
    Once,
    Session,
    Project,
}

#[derive(Debug, Model)]
#[table = "approval_decision"]
pub(super) struct ApprovalDecisionRow {
    #[key]
    #[auto]
    pub(super) decision_seq: i64,
    pub(super) call_entry: EntryOrdinal,
    pub(super) action_kind: ActionKindRow,
    pub(super) resource: String,
    pub(super) verdict: VerdictRow,
    pub(super) reason: Option<String>,
    pub(super) outcome: OutcomeRow,
    pub(super) grant_scope: Option<GrantScopeRow>,
    pub(super) created_at_ms: TimestampMs,
}

pub(crate) fn session_models() -> toasty::ModelSet {
    toasty::models!(
        MessageEntryRow,
        SessionMetadataRow,
        DurableInputRow,
        LiveContextRow,
        OutputFileRow,
        SessionGrantRow,
        ApprovalDecisionRow
    )
}

pub(crate) fn project_models() -> toasty::ModelSet {
    toasty::models!(ProjectGrantRow)
}

impl ActionKindRow {
    pub(super) fn parse(value: &str) -> Option<Self> {
        match value {
            "command" => Some(Self::Command),
            "path" => Some(Self::PathScope),
            "egress" => Some(Self::Egress),
            _ => None,
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::PathScope => "path",
            Self::Egress => "egress",
        }
    }
}

impl VerdictRow {
    pub(super) fn parse(value: &str) -> Option<Self> {
        match value {
            "static_allow" => Some(Self::StaticAllow),
            "stored_grant" => Some(Self::StoredGrant),
            "reviewer_allow" => Some(Self::ReviewerAllow),
            "reviewer_ask" => Some(Self::ReviewerAsk),
            "reviewer_deny" => Some(Self::ReviewerDeny),
            "unavailable" => Some(Self::Unavailable),
            "malformed" => Some(Self::Malformed),
            _ => None,
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::StaticAllow => "static_allow",
            Self::StoredGrant => "stored_grant",
            Self::ReviewerAllow => "reviewer_allow",
            Self::ReviewerAsk => "reviewer_ask",
            Self::ReviewerDeny => "reviewer_deny",
            Self::Unavailable => "unavailable",
            Self::Malformed => "malformed",
        }
    }
}

impl OutcomeRow {
    pub(super) fn parse(value: &str) -> Option<Self> {
        match value {
            "allowed" => Some(Self::Allowed),
            "denied" => Some(Self::Denied),
            _ => None,
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::Denied => "denied",
        }
    }
}

impl GrantScopeRow {
    pub(super) fn parse(value: &str) -> Option<Self> {
        match value {
            "once" => Some(Self::Once),
            "session" => Some(Self::Session),
            "project" => Some(Self::Project),
            _ => None,
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Session => "session",
            Self::Project => "project",
        }
    }
}
