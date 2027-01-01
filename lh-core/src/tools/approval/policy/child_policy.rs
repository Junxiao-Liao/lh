use std::path::Path;

use rust_i18n::t;

use crate::tools::approval::{
    action::Action,
    command_tokens::{self, SyntaxDetail, TokenError},
    path_resolution,
    policy::{GateOutcome, prepare},
    shell_kind::ShellKind,
    static_gate::{self, PathArgumentError},
    strings::{
        CHILD_POLICY_COMMAND, CHILD_POLICY_COMMAND_ARGUMENT, CHILD_POLICY_COMMAND_EMPTY,
        CHILD_POLICY_COMMAND_EMPTY_ARGUMENT, CHILD_POLICY_COMMAND_MISSING_ARGUMENT,
        CHILD_POLICY_COMMAND_PATH_OUTSIDE, CHILD_POLICY_COMMAND_PATH_UNRESOLVABLE,
        CHILD_POLICY_COMMAND_PROGRAM, CHILD_POLICY_COMMAND_SEPARATOR, CHILD_POLICY_COMMAND_SYNTAX,
        CHILD_POLICY_COMMAND_UNTERMINATED_QUOTE, CHILD_POLICY_DELEGATION, CHILD_POLICY_WRITE,
        SYNTAX_CHAINING, SYNTAX_COMMENT, SYNTAX_CONTROL_CHAR, SYNTAX_ENV_ASSIGNMENT, SYNTAX_ESCAPE,
        SYNTAX_EXPANSION, SYNTAX_NEWLINE, SYNTAX_OTHER, SYNTAX_PIPE, SYNTAX_REDIRECTION,
        SYNTAX_SUBSHELL, SYNTAX_SUBSTITUTION,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolPolicy {
    #[default]
    Normal,
    ReadOnly,
    Headless {
        allow_mutations: bool,
    },
}

pub(crate) fn denial(
    policy: ToolPolicy,
    action: &Action,
    prepared: &prepare::PreparedAction,
    workspace_root: &Path,
    shell: ShellKind,
) -> Option<String> {
    if !matches!(policy, ToolPolicy::ReadOnly) {
        return None;
    }
    match action {
        Action::Command(command) => {
            if prepared.gate_outcome == GateOutcome::Allowlisted {
                None
            } else {
                Some(command_denial_reason(
                    &command.command,
                    &prepared.working_directory,
                    workspace_root,
                    shell,
                ))
            }
        }
        Action::PathWrite(_) => Some(t!(CHILD_POLICY_WRITE).to_string()),
        Action::SubagentSpawn(_) | Action::SubagentWrite(_) | Action::DynamicWorkflowScript(_) => {
            Some(t!(CHILD_POLICY_DELEGATION).to_string())
        }
        Action::PathRead(_) | Action::Egress(_) => None,
        Action::McpToolCall(call) => {
            if call.read_only_hint {
                None
            } else {
                Some(t!(CHILD_POLICY_DELEGATION).to_string())
            }
        }
    }
}

fn command_denial_reason(
    command: &str,
    working_directory: &Path,
    workspace_root: &Path,
    shell: ShellKind,
) -> String {
    let tokens = match command_tokens::parse_for(shell, command) {
        Ok(tokens) => tokens,
        Err(TokenError::Empty) => return t!(CHILD_POLICY_COMMAND_EMPTY).to_string(),
        Err(TokenError::UnterminatedQuote) => {
            return t!(CHILD_POLICY_COMMAND_UNTERMINATED_QUOTE).to_string();
        }
        Err(TokenError::EmptyToken) => return t!(CHILD_POLICY_COMMAND_EMPTY_ARGUMENT).to_string(),
        Err(TokenError::SeparatorInToken) => {
            return t!(CHILD_POLICY_COMMAND_SEPARATOR).to_string();
        }
        Err(TokenError::UnsupportedSyntax(detail)) => {
            let label = t!(syntax_detail_key(detail));
            return t!(CHILD_POLICY_COMMAND_SYNTAX, detail = label.as_ref()).to_string();
        }
    };
    if !static_gate::has_rule_for(shell, &tokens) {
        return t!(
            CHILD_POLICY_COMMAND_PROGRAM,
            program = tokens.program.as_str(),
            allowed = static_gate::allowed_programs(shell)
        )
        .to_string();
    }
    let raw_paths = match static_gate::check_path_arguments_for(shell, &tokens) {
        Ok(paths) => paths,
        Err(PathArgumentError::DisallowedArgument(argument)) => {
            return t!(
                CHILD_POLICY_COMMAND_ARGUMENT,
                argument = argument,
                program = tokens.program.as_str()
            )
            .to_string();
        }
        Err(PathArgumentError::MissingArgument) => {
            return t!(
                CHILD_POLICY_COMMAND_MISSING_ARGUMENT,
                program = tokens.program.as_str()
            )
            .to_string();
        }
    };
    for raw in raw_paths {
        match path_resolution::resolve(working_directory, raw) {
            Ok(path) if !prepare::is_readable_without_approval(workspace_root, &path) => {
                return t!(CHILD_POLICY_COMMAND_PATH_OUTSIDE, path = raw).to_string();
            }
            Ok(_) => {}
            Err(_) => {
                return t!(CHILD_POLICY_COMMAND_PATH_UNRESOLVABLE, path = raw).to_string();
            }
        }
    }
    t!(CHILD_POLICY_COMMAND).to_string()
}

fn syntax_detail_key(detail: SyntaxDetail) -> &'static str {
    match detail {
        SyntaxDetail::Pipe => SYNTAX_PIPE,
        SyntaxDetail::Chaining => SYNTAX_CHAINING,
        SyntaxDetail::Redirection => SYNTAX_REDIRECTION,
        SyntaxDetail::Subshell => SYNTAX_SUBSHELL,
        SyntaxDetail::Substitution => SYNTAX_SUBSTITUTION,
        SyntaxDetail::Expansion => SYNTAX_EXPANSION,
        SyntaxDetail::Escape => SYNTAX_ESCAPE,
        SyntaxDetail::Comment => SYNTAX_COMMENT,
        SyntaxDetail::Newline => SYNTAX_NEWLINE,
        SyntaxDetail::EnvAssignment => SYNTAX_ENV_ASSIGNMENT,
        SyntaxDetail::ControlChar => SYNTAX_CONTROL_CHAR,
        SyntaxDetail::Other => SYNTAX_OTHER,
    }
}
