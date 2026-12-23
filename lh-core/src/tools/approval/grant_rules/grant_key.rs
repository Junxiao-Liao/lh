use std::path::PathBuf;

use crate::store::TimestampMs;

use crate::tools::approval::grants::{GrantColumns, GrantId, GrantKind, GrantRow};

use crate::tools::approval::{
    action::Action, command_tokens::CommandTokens, path_scope::common_scope,
    verdict::StoredGrantScope,
};

const PREFIX_SEPARATOR: char = '\u{1f}';

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrantKey {
    Command {
        program: String,
        arguments: Vec<String>,
        path_scope: PathBuf,
    },
    Path {
        path: PathBuf,
    },
    PathWrite {
        path: PathBuf,
    },
    Egress {
        host: String,
    },
    SubagentModel {
        agent: String,
        model: String,
    },
    SubagentWrite {
        agent: String,
        revision: String,
    },
    DynamicWorkflowScript {
        digest: String,
    },
    DynamicWorkflowFanout,
    McpTool {
        server: String,
        tool: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantRecord {
    pub id: GrantId,
    pub key: GrantKey,
    pub scope: StoredGrantScope,
    pub created_at: TimestampMs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GrantKeyError {
    UnparsedCommand,
    UnresolvedPath,
    InvalidResource,
    InvalidRow,
    InvalidPrefix,
}

impl GrantKey {
    pub(crate) fn for_action(
        action: &Action,
        tokens: Option<&CommandTokens>,
        resolved_paths: &[PathBuf],
    ) -> Result<Self, GrantKeyError> {
        match action {
            Action::Command(command) => {
                let tokens = tokens.ok_or(GrantKeyError::UnparsedCommand)?;
                let path_scope = if resolved_paths.is_empty() {
                    command.working_directory.clone()
                } else {
                    common_scope(resolved_paths).ok_or(GrantKeyError::UnresolvedPath)?
                };
                if !path_scope.is_absolute() {
                    return Err(GrantKeyError::UnresolvedPath);
                }
                Ok(Self::Command {
                    program: tokens.program.clone(),
                    arguments: tokens.arguments.clone(),
                    path_scope,
                })
            }
            Action::PathRead(read) => {
                if !read.path.is_absolute() {
                    return Err(GrantKeyError::UnresolvedPath);
                }
                Ok(Self::Path {
                    path: read.path.clone(),
                })
            }
            Action::PathWrite(write) => {
                if !write.path.is_absolute() {
                    return Err(GrantKeyError::UnresolvedPath);
                }
                Ok(Self::PathWrite {
                    path: write.path.clone(),
                })
            }
            Action::Egress(egress) => {
                if egress.host.is_empty() {
                    return Err(GrantKeyError::InvalidResource);
                }
                Ok(Self::Egress {
                    host: egress.host.to_ascii_lowercase(),
                })
            }
            Action::MemoryWrite(_) => Err(GrantKeyError::InvalidResource),
            Action::SubagentSpawn(spawn) => {
                if spawn.agent.is_empty() || spawn.model.is_empty() {
                    return Err(GrantKeyError::InvalidResource);
                }
                Ok(Self::SubagentModel {
                    agent: spawn.agent.clone(),
                    model: spawn.model.clone(),
                })
            }
            Action::SubagentWrite(write) => {
                if write.agent.is_empty() || write.policy_revision.is_empty() {
                    return Err(GrantKeyError::InvalidResource);
                }
                Ok(Self::SubagentWrite {
                    agent: write.agent.clone(),
                    revision: write.policy_revision.clone(),
                })
            }
            Action::DynamicWorkflowScript(script) => {
                if script.digest.is_empty() {
                    return Err(GrantKeyError::InvalidResource);
                }
                Ok(Self::DynamicWorkflowScript {
                    digest: script.digest.clone(),
                })
            }
            Action::DynamicWorkflowFanout(_) => Ok(Self::DynamicWorkflowFanout),
            Action::McpToolCall(call) => {
                if call.server.is_empty() || call.tool.is_empty() {
                    return Err(GrantKeyError::InvalidResource);
                }
                Ok(Self::McpTool {
                    server: call.server.clone(),
                    tool: call.tool.clone(),
                })
            }
        }
    }

    pub(crate) fn columns(&self) -> GrantColumns {
        match self {
            Self::Command {
                program,
                arguments,
                path_scope,
            } => GrantColumns::command(
                program.clone(),
                encode_arguments(arguments),
                path_scope.display().to_string(),
            ),
            Self::Path { path } => GrantColumns::path(path.display().to_string()),
            Self::PathWrite { path } => GrantColumns::path_write(path.display().to_string()),
            Self::Egress { host } => GrantColumns::egress(host.clone()),
            Self::SubagentModel { agent, model } => {
                GrantColumns::subagent_model(agent.clone(), model.clone())
            }
            Self::SubagentWrite { agent, revision } => {
                GrantColumns::subagent_write(agent.clone(), revision.clone())
            }
            Self::DynamicWorkflowScript { digest } => {
                GrantColumns::dynamic_workflow_script(digest.clone())
            }
            Self::DynamicWorkflowFanout => GrantColumns::dynamic_workflow_fanout(),
            Self::McpTool { server, tool } => GrantColumns::mcp_tool(server.clone(), tool.clone()),
        }
    }

    pub(crate) fn from_row(
        row: &GrantRow,
        scope: StoredGrantScope,
    ) -> Result<GrantRecord, GrantKeyError> {
        let key = match row.columns.kind {
            GrantKind::Command => {
                let program = row
                    .columns
                    .program
                    .clone()
                    .ok_or(GrantKeyError::InvalidRow)?;
                let prefix = row
                    .columns
                    .argument_prefix
                    .as_deref()
                    .ok_or(GrantKeyError::InvalidRow)?;
                let path_scope = row
                    .columns
                    .path_scope
                    .clone()
                    .ok_or(GrantKeyError::InvalidRow)?;
                if program.is_empty() || path_scope.is_empty() {
                    return Err(GrantKeyError::InvalidRow);
                }
                let path_scope = PathBuf::from(path_scope);
                if !path_scope.is_absolute() {
                    return Err(GrantKeyError::InvalidRow);
                }
                Self::Command {
                    program,
                    arguments: decode_arguments(prefix)?,
                    path_scope,
                }
            }
            GrantKind::Path => {
                let path = row
                    .columns
                    .path_scope
                    .clone()
                    .ok_or(GrantKeyError::InvalidRow)?;
                if path.is_empty() {
                    return Err(GrantKeyError::InvalidRow);
                }
                let path = PathBuf::from(path);
                if !path.is_absolute() {
                    return Err(GrantKeyError::InvalidRow);
                }
                Self::Path { path }
            }
            GrantKind::PathWrite => {
                let path = row
                    .columns
                    .path_scope
                    .clone()
                    .ok_or(GrantKeyError::InvalidRow)?;
                if path.is_empty() {
                    return Err(GrantKeyError::InvalidRow);
                }
                let path = PathBuf::from(path);
                if !path.is_absolute() {
                    return Err(GrantKeyError::InvalidRow);
                }
                Self::PathWrite { path }
            }
            GrantKind::Egress => {
                let host = row.columns.host.clone().ok_or(GrantKeyError::InvalidRow)?;
                if host.is_empty() {
                    return Err(GrantKeyError::InvalidRow);
                }
                Self::Egress { host }
            }
            GrantKind::SubagentModel => {
                let agent = row.columns.agent.clone().ok_or(GrantKeyError::InvalidRow)?;
                let model = row.columns.model.clone().ok_or(GrantKeyError::InvalidRow)?;
                if agent.is_empty() || model.is_empty() {
                    return Err(GrantKeyError::InvalidRow);
                }
                Self::SubagentModel { agent, model }
            }
            GrantKind::SubagentWrite => {
                let agent = row.columns.agent.clone().ok_or(GrantKeyError::InvalidRow)?;
                let revision = row
                    .columns
                    .revision
                    .clone()
                    .ok_or(GrantKeyError::InvalidRow)?;
                if agent.is_empty() || revision.is_empty() {
                    return Err(GrantKeyError::InvalidRow);
                }
                Self::SubagentWrite { agent, revision }
            }
            GrantKind::DynamicWorkflowScript => {
                let digest = row
                    .columns
                    .digest
                    .clone()
                    .ok_or(GrantKeyError::InvalidRow)?;
                if digest.is_empty() {
                    return Err(GrantKeyError::InvalidRow);
                }
                Self::DynamicWorkflowScript { digest }
            }
            GrantKind::DynamicWorkflowFanout => Self::DynamicWorkflowFanout,
            GrantKind::McpToolCall => {
                let server = row.columns.host.clone().ok_or(GrantKeyError::InvalidRow)?;
                let tool = row
                    .columns
                    .program
                    .clone()
                    .ok_or(GrantKeyError::InvalidRow)?;
                if server.is_empty() || tool.is_empty() {
                    return Err(GrantKeyError::InvalidRow);
                }
                Self::McpTool { server, tool }
            }
        };
        Ok(GrantRecord {
            id: row.id,
            key,
            scope,
            created_at: row.created_at,
        })
    }
}

pub(crate) fn path_arguments(tokens: &CommandTokens) -> Vec<&str> {
    let mut paths = Vec::new();
    let mut after_separator = false;
    for argument in &tokens.arguments {
        if after_separator {
            paths.push(argument.as_str());
            continue;
        }
        if argument == "--" {
            after_separator = true;
            continue;
        }
        if argument.starts_with('-') && argument.len() > 1 {
            continue;
        }
        paths.push(argument.as_str());
    }
    paths
}

fn encode_arguments(arguments: &[String]) -> String {
    arguments.join(&PREFIX_SEPARATOR.to_string())
}

fn decode_arguments(encoded: &str) -> Result<Vec<String>, GrantKeyError> {
    if encoded.is_empty() {
        return Ok(Vec::new());
    }
    let arguments: Vec<String> = encoded.split(PREFIX_SEPARATOR).map(str::to_owned).collect();
    if arguments.iter().any(String::is_empty) {
        return Err(GrantKeyError::InvalidPrefix);
    }
    Ok(arguments)
}
