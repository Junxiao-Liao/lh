use toasty::Model;
use toasty::schema::Model as _;

use crate::store::TimestampMs;

#[derive(Debug, toasty::Embed, Clone, Copy, PartialEq, Eq)]
pub(super) enum GrantKindRow {
    Command,
    #[column(variant = "path-read")]
    PathScope,
    #[column(variant = "path-write")]
    PathWrite,
    Egress,
    #[column(variant = "subagent-model")]
    SubagentModel,
    #[column(variant = "subagent-write")]
    SubagentWrite,
    #[column(variant = "dynamic-workflow-script")]
    DynamicWorkflowScript,
    #[column(variant = "dynamic-workflow-fanout")]
    DynamicWorkflowFanout,
    #[column(variant = "mcp-tool-call")]
    McpToolCall,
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
    pub(super) agent: Option<String>,
    pub(super) model: Option<String>,
    pub(super) revision: Option<String>,
    pub(super) digest: Option<String>,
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
    pub(super) agent: Option<String>,
    pub(super) model: Option<String>,
    pub(super) revision: Option<String>,
    pub(super) digest: Option<String>,
    pub(super) created_at_ms: TimestampMs,
}

pub(crate) fn register_session(set: &mut toasty::ModelSet) {
    SessionGrantRow::register(set);
}

pub(crate) fn register_project(set: &mut toasty::ModelSet) {
    ProjectGrantRow::register(set);
}
