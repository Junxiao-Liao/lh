use toasty::Model;
use toasty::schema::Model as _;

use crate::{entry_tree::EntryOrdinal, store::TimestampMs};

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum ActionKindRow {
    Command,
    #[column(variant = "path-read")]
    PathRead,
    #[column(variant = "path-write")]
    PathWrite,
    Egress,
    #[column(variant = "memory-write")]
    MemoryWrite,
    #[column(variant = "subagent-spawn")]
    SubagentSpawn,
    #[column(variant = "subagent-write")]
    SubagentWrite,
    #[column(variant = "dynamic-workflow-script")]
    DynamicWorkflowScript,
    #[column(variant = "dynamic-workflow-fanout")]
    DynamicWorkflowFanout,
    #[column(variant = "external-permission")]
    ExternalPermission,
    #[column(variant = "mcp-tool-call")]
    McpToolCall,
}

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum VerdictRow {
    StaticAllow,
    StoredGrant,
    ReviewerAllow,
    ReviewerAsk,
    ModeAllow,
    PolicyDenied,
    Unavailable,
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
    #[index]
    pub(super) call_entry: EntryOrdinal,
    pub(super) action_kind: ActionKindRow,
    pub(super) resource: String,
    pub(super) verdict: VerdictRow,
    pub(super) reason: Option<String>,
    pub(super) outcome: OutcomeRow,
    pub(super) grant_scope: Option<GrantScopeRow>,
    pub(super) created_at_ms: TimestampMs,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ApprovalDecisionRow::register(set);
}

impl ActionKindRow {
    pub(super) fn parse_runtime(value: &str) -> Option<Self> {
        match value {
            "command" => Some(Self::Command),
            "path-read" => Some(Self::PathRead),
            "path-write" => Some(Self::PathWrite),
            "egress" => Some(Self::Egress),
            "memory-write" => Some(Self::MemoryWrite),
            "subagent-spawn" => Some(Self::SubagentSpawn),
            "subagent-write" => Some(Self::SubagentWrite),
            "dynamic-workflow-script" => Some(Self::DynamicWorkflowScript),
            "dynamic-workflow-fanout" => Some(Self::DynamicWorkflowFanout),
            "external-permission" => Some(Self::ExternalPermission),
            "mcp-tool-call" => Some(Self::McpToolCall),
            _ => None,
        }
    }

    pub(super) fn as_runtime_str(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::PathRead => "path-read",
            Self::PathWrite => "path-write",
            Self::Egress => "egress",
            Self::MemoryWrite => "memory-write",
            Self::SubagentSpawn => "subagent-spawn",
            Self::SubagentWrite => "subagent-write",
            Self::DynamicWorkflowScript => "dynamic-workflow-script",
            Self::DynamicWorkflowFanout => "dynamic-workflow-fanout",
            Self::ExternalPermission => "external-permission",
            Self::McpToolCall => "mcp-tool-call",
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
            "mode_allow" => Some(Self::ModeAllow),
            "policy_denied" => Some(Self::PolicyDenied),
            "unavailable" => Some(Self::Unavailable),
            _ => None,
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::StaticAllow => "static_allow",
            Self::StoredGrant => "stored_grant",
            Self::ReviewerAllow => "reviewer_allow",
            Self::ReviewerAsk => "reviewer_ask",
            Self::ModeAllow => "mode_allow",
            Self::PolicyDenied => "policy_denied",
            Self::Unavailable => "unavailable",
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
