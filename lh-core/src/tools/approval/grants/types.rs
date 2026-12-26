use crate::store::TimestampMs;

use super::orm::GrantKindRow;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GrantId(pub i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantKind {
    Command,
    Path,
    PathWrite,
    Egress,
    SubagentModel,
    SubagentWrite,
    DynamicWorkflowScript,
    DynamicWorkflowFanout,
    McpToolCall,
}

impl GrantKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Path => "path-read",
            Self::PathWrite => "path-write",
            Self::Egress => "egress",
            Self::SubagentModel => "subagent-model",
            Self::SubagentWrite => "subagent-write",
            Self::DynamicWorkflowScript => "dynamic-workflow-script",
            Self::DynamicWorkflowFanout => "dynamic-workflow-fanout",
            Self::McpToolCall => "mcp-tool-call",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantColumns {
    pub kind: GrantKind,
    pub program: Option<String>,
    pub argument_prefix: Option<String>,
    pub path_scope: Option<String>,
    pub host: Option<String>,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub revision: Option<String>,
    pub digest: Option<String>,
}

impl GrantColumns {
    pub fn command(
        program: impl Into<String>,
        argument_prefix: impl Into<String>,
        path_scope: impl Into<String>,
    ) -> Self {
        Self {
            kind: GrantKind::Command,
            program: Some(program.into()),
            argument_prefix: Some(argument_prefix.into()),
            path_scope: Some(path_scope.into()),
            host: None,
            agent: None,
            model: None,
            revision: None,
            digest: None,
        }
    }

    pub fn command_text(text: impl Into<String>, directory: impl Into<String>) -> Self {
        Self {
            kind: GrantKind::Command,
            program: None,
            argument_prefix: Some(text.into()),
            path_scope: Some(directory.into()),
            host: None,
            agent: None,
            model: None,
            revision: None,
            digest: None,
        }
    }

    pub fn path(path_scope: impl Into<String>) -> Self {
        Self {
            kind: GrantKind::Path,
            program: None,
            argument_prefix: None,
            path_scope: Some(path_scope.into()),
            host: None,
            agent: None,
            model: None,
            revision: None,
            digest: None,
        }
    }

    pub fn path_write(path_scope: impl Into<String>) -> Self {
        Self {
            kind: GrantKind::PathWrite,
            program: None,
            argument_prefix: None,
            path_scope: Some(path_scope.into()),
            host: None,
            agent: None,
            model: None,
            revision: None,
            digest: None,
        }
    }

    pub fn egress(host: impl Into<String>) -> Self {
        Self {
            kind: GrantKind::Egress,
            program: None,
            argument_prefix: None,
            path_scope: None,
            host: Some(host.into()),
            agent: None,
            model: None,
            revision: None,
            digest: None,
        }
    }

    pub fn subagent_model(agent: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            kind: GrantKind::SubagentModel,
            program: None,
            argument_prefix: None,
            path_scope: None,
            host: None,
            agent: Some(agent.into()),
            model: Some(model.into()),
            revision: None,
            digest: None,
        }
    }

    pub fn subagent_write(agent: impl Into<String>, revision: impl Into<String>) -> Self {
        Self {
            kind: GrantKind::SubagentWrite,
            program: None,
            argument_prefix: None,
            path_scope: None,
            host: None,
            agent: Some(agent.into()),
            model: None,
            revision: Some(revision.into()),
            digest: None,
        }
    }

    pub fn dynamic_workflow_script(digest: impl Into<String>) -> Self {
        Self {
            kind: GrantKind::DynamicWorkflowScript,
            program: None,
            argument_prefix: None,
            path_scope: None,
            host: None,
            agent: None,
            model: None,
            revision: None,
            digest: Some(digest.into()),
        }
    }

    pub fn dynamic_workflow_fanout() -> Self {
        Self {
            kind: GrantKind::DynamicWorkflowFanout,
            program: None,
            argument_prefix: None,
            path_scope: None,
            host: None,
            agent: None,
            model: None,
            revision: None,
            digest: None,
        }
    }

    pub fn mcp_tool(server: impl Into<String>, tool: impl Into<String>) -> Self {
        Self {
            kind: GrantKind::McpToolCall,
            program: Some(tool.into()),
            argument_prefix: None,
            path_scope: None,
            host: Some(server.into()),
            agent: None,
            model: None,
            revision: None,
            digest: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantRow {
    pub id: GrantId,
    pub columns: GrantColumns,
    pub created_at: TimestampMs,
}

impl From<GrantKind> for GrantKindRow {
    fn from(kind: GrantKind) -> Self {
        match kind {
            GrantKind::Command => Self::Command,
            GrantKind::Path => Self::PathScope,
            GrantKind::PathWrite => Self::PathWrite,
            GrantKind::Egress => Self::Egress,
            GrantKind::SubagentModel => Self::SubagentModel,
            GrantKind::SubagentWrite => Self::SubagentWrite,
            GrantKind::DynamicWorkflowScript => Self::DynamicWorkflowScript,
            GrantKind::DynamicWorkflowFanout => Self::DynamicWorkflowFanout,
            GrantKind::McpToolCall => Self::McpToolCall,
        }
    }
}

impl From<GrantKindRow> for GrantKind {
    fn from(kind: GrantKindRow) -> Self {
        match kind {
            GrantKindRow::Command => Self::Command,
            GrantKindRow::PathScope => Self::Path,
            GrantKindRow::PathWrite => Self::PathWrite,
            GrantKindRow::Egress => Self::Egress,
            GrantKindRow::SubagentModel => Self::SubagentModel,
            GrantKindRow::SubagentWrite => Self::SubagentWrite,
            GrantKindRow::DynamicWorkflowScript => Self::DynamicWorkflowScript,
            GrantKindRow::DynamicWorkflowFanout => Self::DynamicWorkflowFanout,
            GrantKindRow::McpToolCall => Self::McpToolCall,
        }
    }
}
