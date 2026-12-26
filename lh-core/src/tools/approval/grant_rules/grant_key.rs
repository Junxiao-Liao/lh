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
    CommandText {
        command: String,
        directory: PathBuf,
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
            Self::CommandText { command, directory } => {
                GrantColumns::command_text(command.clone(), directory.display().to_string())
            }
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
        Ok(GrantRecord {
            id: row.id,
            key: Self::from_columns(&row.columns)?,
            scope,
            created_at: row.created_at,
        })
    }

    fn from_columns(columns: &GrantColumns) -> Result<Self, GrantKeyError> {
        Ok(match columns.kind {
            GrantKind::Command if columns.program.is_none() => Self::CommandText {
                command: non_empty(columns.argument_prefix.as_deref())?,
                directory: absolute_path(columns.path_scope.as_deref())?,
            },
            GrantKind::Command => Self::Command {
                program: non_empty(columns.program.as_deref())?,
                arguments: decode_arguments(
                    columns
                        .argument_prefix
                        .as_deref()
                        .ok_or(GrantKeyError::InvalidRow)?,
                )?,
                path_scope: absolute_path(columns.path_scope.as_deref())?,
            },
            GrantKind::Path => Self::Path {
                path: absolute_path(columns.path_scope.as_deref())?,
            },
            GrantKind::PathWrite => Self::PathWrite {
                path: absolute_path(columns.path_scope.as_deref())?,
            },
            GrantKind::Egress => Self::Egress {
                host: non_empty(columns.host.as_deref())?,
            },
            GrantKind::SubagentModel => Self::SubagentModel {
                agent: non_empty(columns.agent.as_deref())?,
                model: non_empty(columns.model.as_deref())?,
            },
            GrantKind::SubagentWrite => Self::SubagentWrite {
                agent: non_empty(columns.agent.as_deref())?,
                revision: non_empty(columns.revision.as_deref())?,
            },
            GrantKind::DynamicWorkflowScript => Self::DynamicWorkflowScript {
                digest: non_empty(columns.digest.as_deref())?,
            },
            GrantKind::DynamicWorkflowFanout => Self::DynamicWorkflowFanout,
            GrantKind::McpToolCall => Self::McpTool {
                server: non_empty(columns.host.as_deref())?,
                tool: non_empty(columns.program.as_deref())?,
            },
        })
    }
}

impl GrantRow {
    pub fn key(&self) -> Option<GrantKey> {
        GrantKey::from_columns(&self.columns).ok()
    }
}

fn non_empty(value: Option<&str>) -> Result<String, GrantKeyError> {
    value
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or(GrantKeyError::InvalidRow)
}

fn absolute_path(value: Option<&str>) -> Result<PathBuf, GrantKeyError> {
    let raw = non_empty(value)?;
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        return Err(GrantKeyError::InvalidRow);
    }
    Ok(path)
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
