use std::path::PathBuf;

use crate::store::TimestampMs;

use super::grants::{GrantColumns, GrantId, GrantKind, GrantRow};

use super::{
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
    WorkflowScript {
        digest: String,
    },
    WorkflowFanout,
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
            Action::MemoryWrite(_) | Action::ExternalPermission(_) => {
                Err(GrantKeyError::InvalidResource)
            }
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
            Action::WorkflowScript(script) => {
                if script.digest.is_empty() {
                    return Err(GrantKeyError::InvalidResource);
                }
                Ok(Self::WorkflowScript {
                    digest: script.digest.clone(),
                })
            }
            Action::WorkflowFanout(_) => Ok(Self::WorkflowFanout),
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
            Self::WorkflowScript { digest } => GrantColumns::workflow_script(digest.clone()),
            Self::WorkflowFanout => GrantColumns::workflow_fanout(),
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
                let revision = row.columns.revision.clone().ok_or(GrantKeyError::InvalidRow)?;
                if agent.is_empty() || revision.is_empty() {
                    return Err(GrantKeyError::InvalidRow);
                }
                Self::SubagentWrite { agent, revision }
            }
            GrantKind::WorkflowScript => {
                let digest = row.columns.digest.clone().ok_or(GrantKeyError::InvalidRow)?;
                if digest.is_empty() {
                    return Err(GrantKeyError::InvalidRow);
                }
                Self::WorkflowScript { digest }
            }
            GrantKind::WorkflowFanout => Self::WorkflowFanout,
        };
        Ok(GrantRecord {
            id: row.id,
            key,
            scope,
            created_at: row.created_at,
        })
    }
}

pub fn path_arguments(tokens: &CommandTokens) -> Vec<&str> {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::tools::approval::{command_tokens::parse_for, shell_kind::ShellKind};

    fn abs(suffix: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!("C:\\{}", suffix.replace('/', "\\")))
        } else {
            PathBuf::from(format!("/{suffix}"))
        }
    }

    fn command(command: &str) -> Action {
        Action::Command(super::super::action::CommandAction {
            command: command.into(),
            working_directory: abs("work"),
            location: super::super::action::ExecutionLocation::Host,
        })
    }

    #[test]
    fn a_command_key_uses_the_working_directory_when_there_are_no_paths() {
        let tokens = parse_for(ShellKind::Bash, "git status").unwrap();
        let key = GrantKey::for_action(&command("git status"), Some(&tokens), &[]).unwrap();
        assert_eq!(
            key,
            GrantKey::Command {
                program: "git".into(),
                arguments: vec!["status".into()],
                path_scope: abs("work"),
            }
        );
    }

    #[test]
    fn a_command_key_uses_the_common_path_scope() {
        let tokens = parse_for(ShellKind::Bash, "cat a.txt b.txt").unwrap();
        let paths = [abs("work/a.txt"), abs("work/b.txt")];
        let key = GrantKey::for_action(&command("cat a.txt b.txt"), Some(&tokens), &paths).unwrap();
        assert_eq!(
            key,
            GrantKey::Command {
                program: "cat".into(),
                arguments: vec!["a.txt".into(), "b.txt".into()],
                path_scope: abs("work"),
            }
        );
    }

    #[test]
    fn an_unparsed_command_has_no_forever_key() {
        assert_eq!(
            GrantKey::for_action(&command("cat a | wc -l"), None, &[]),
            Err(GrantKeyError::UnparsedCommand)
        );
    }

    #[test]
    fn a_key_round_trips_through_columns() {
        let tokens = parse_for(ShellKind::Bash, "cat a.txt").unwrap();
        let paths = [abs("work/a.txt")];
        let key = GrantKey::for_action(&command("cat a.txt"), Some(&tokens), &paths).unwrap();
        let row = GrantRow {
            id: GrantId(7),
            columns: key.columns(),
            created_at: TimestampMs(9),
        };
        let record = GrantKey::from_row(&row, StoredGrantScope::Session).unwrap();
        assert_eq!(record.id, GrantId(7));
        assert_eq!(record.key, key);
        assert_eq!(record.scope, StoredGrantScope::Session);
        assert_eq!(record.created_at, TimestampMs(9));
    }

    #[test]
    fn path_and_egress_keys_round_trip() {
        let path = GrantKey::Path { path: abs("work/a") };
        let row = GrantRow {
            id: GrantId(1),
            columns: path.columns(),
            created_at: TimestampMs(1),
        };
        assert_eq!(
            GrantKey::from_row(&row, StoredGrantScope::Project)
                .unwrap()
                .key,
            path
        );

        let egress = GrantKey::Egress {
            host: "example.com".into(),
        };
        let row = GrantRow {
            id: GrantId(2),
            columns: egress.columns(),
            created_at: TimestampMs(1),
        };
        assert_eq!(
            GrantKey::from_row(&row, StoredGrantScope::Session)
                .unwrap()
                .key,
            egress
        );
    }

    #[test]
    fn an_empty_prefix_is_no_arguments_and_an_empty_token_is_corrupt() {
        assert_eq!(decode_arguments(""), Ok(Vec::new()));
        assert_eq!(
            decode_arguments("a\u{1f}b"),
            Ok(vec!["a".into(), "b".into()])
        );
        assert_eq!(
            decode_arguments("a\u{1f}\u{1f}b"),
            Err(GrantKeyError::InvalidPrefix)
        );
    }

    #[test]
    fn a_relative_stored_scope_is_corrupt() {
        let row = GrantRow {
            id: GrantId(1),
            columns: GrantColumns::path("relative/path"),
            created_at: TimestampMs(1),
        };
        assert_eq!(
            GrantKey::from_row(&row, StoredGrantScope::Session),
            Err(GrantKeyError::InvalidRow)
        );
    }
}
