use std::path::{Path, PathBuf};

use crate::tools::approval::{
    action::Action, command_tokens::CommandTokens, grant_key::GrantKey, path_scope::is_within,
    shell_kind::ShellKind,
};

pub(crate) fn matches_for(
    shell: ShellKind,
    key: &GrantKey,
    action: &Action,
    tokens: Option<&CommandTokens>,
    resolved_paths: Option<&[PathBuf]>,
    working_directory: &Path,
) -> bool {
    match (key, action) {
        (
            GrantKey::Command {
                program,
                arguments,
                path_scope,
            },
            Action::Command(_),
        ) => {
            let (Some(tokens), Some(resolved_paths)) = (tokens, resolved_paths) else {
                return false;
            };
            let program_matches = match shell {
                ShellKind::Bash => tokens.program == *program,
                ShellKind::PowerShell => tokens.program.eq_ignore_ascii_case(program),
            };
            if !program_matches || !tokens.arguments.starts_with(arguments) {
                return false;
            }
            if resolved_paths.is_empty() {
                is_within(path_scope, working_directory)
            } else {
                resolved_paths
                    .iter()
                    .all(|path| is_within(path_scope, path))
            }
        }
        (GrantKey::CommandText { command, directory }, Action::Command(asked)) => {
            asked.command == *command && working_directory == directory
        }
        (GrantKey::Path { path }, Action::PathRead(read)) => is_within(path, &read.path),
        (GrantKey::PathWrite { path }, Action::PathWrite(write)) => is_within(path, &write.path),
        (GrantKey::Egress { host }, Action::Egress(egress)) => {
            host.eq_ignore_ascii_case(&egress.host)
        }
        (GrantKey::SubagentModel { agent, model }, Action::SubagentSpawn(spawn)) => {
            agent == &spawn.agent && model == &spawn.model
        }
        (GrantKey::SubagentWrite { agent, revision }, Action::SubagentWrite(write)) => {
            agent == &write.agent && revision == &write.policy_revision
        }
        (GrantKey::DynamicWorkflowScript { digest }, Action::DynamicWorkflowScript(script)) => {
            digest == &script.digest
        }
        (GrantKey::DynamicWorkflowFanout, Action::DynamicWorkflowFanout(_)) => true,
        (GrantKey::McpTool { server, tool }, Action::McpToolCall(call)) => {
            server == &call.server && tool == &call.tool
        }
        _ => false,
    }
}
