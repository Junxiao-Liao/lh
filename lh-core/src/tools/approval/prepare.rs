use std::path::{Path, PathBuf};

use super::{
    action::{Action, ExecutionLocation},
    command_tokens::{self, CommandTokens},
    grant_key,
    mode::ApprovalMode,
    mode_transform::{self, VerdictEffect},
    path_resolution,
    path_scope::is_within,
    policy::GateOutcome,
    shell_kind::ShellKind,
    static_gate,
    verdict::VerdictKind,
};

pub(super) struct PreparedAction {
    pub(super) tokens: Option<CommandTokens>,
    pub(super) working_directory: PathBuf,
    pub(super) grant_paths: GrantPaths,
    pub(super) gate_outcome: GateOutcome,
}

pub(super) enum GrantPaths {
    NotApplicable,
    Resolved(Vec<PathBuf>),
    Unresolved,
}

pub(super) fn prepare(action: &Action, workspace_root: &Path, shell: ShellKind) -> PreparedAction {
    match action {
        Action::Command(command) => {
            let working_directory =
                path_resolution::canonicalize_or_keep(&command.working_directory);
            let tokens = command_tokens::parse_for(shell, &command.command).ok();
            let gate_outcome =
                static_gate_outcome(tokens.as_ref(), &working_directory, workspace_root, shell);
            let grant_paths = match tokens.as_ref() {
                Some(tokens) => {
                    let raw_paths = if static_gate::has_rule_for(shell, tokens) {
                        static_gate::path_arguments_for(shell, tokens)
                    } else {
                        Some(grant_key::path_arguments(tokens))
                    };
                    let resolved: Option<Vec<PathBuf>> = match raw_paths {
                        Some(raw_paths) => raw_paths
                            .into_iter()
                            .map(|raw| path_resolution::resolve(&working_directory, raw).ok())
                            .collect(),
                        None => None,
                    };
                    match resolved {
                        Some(paths) => GrantPaths::Resolved(paths),
                        None => GrantPaths::Unresolved,
                    }
                }
                None => GrantPaths::Unresolved,
            };
            PreparedAction {
                tokens,
                working_directory,
                grant_paths,
                gate_outcome,
            }
        }
        Action::PathRead(read) => {
            let path = path_resolution::canonicalize_or_keep(&read.path);
            let gate_outcome = if is_within(workspace_root, &path) {
                GateOutcome::Allowlisted
            } else {
                GateOutcome::NotAllowlisted
            };
            PreparedAction {
                tokens: None,
                working_directory: workspace_root.to_path_buf(),
                grant_paths: GrantPaths::NotApplicable,
                gate_outcome,
            }
        }
        _ => PreparedAction {
            tokens: None,
            working_directory: workspace_root.to_path_buf(),
            grant_paths: GrantPaths::NotApplicable,
            gate_outcome: GateOutcome::NotAllowlisted,
        },
    }
}

pub(super) fn static_gate_outcome(
    tokens: Option<&CommandTokens>,
    working_directory: &Path,
    workspace_root: &Path,
    shell: ShellKind,
) -> GateOutcome {
    let Some(tokens) = tokens else {
        return GateOutcome::NotAllowlisted;
    };
    let Some(raw_paths) = static_gate::path_arguments_for(shell, tokens) else {
        return GateOutcome::NotAllowlisted;
    };
    let resolved: Option<Vec<PathBuf>> = raw_paths
        .into_iter()
        .map(|raw| path_resolution::resolve(working_directory, raw).ok())
        .collect();
    match resolved {
        Some(paths) if paths.iter().all(|path| is_within(workspace_root, path)) => {
            GateOutcome::Allowlisted
        }
        _ => GateOutcome::NotAllowlisted,
    }
}

pub(super) fn is_harness_state_write(action: &Action, workspace_root: &Path) -> bool {
    if action.location() != ExecutionLocation::Sandbox {
        return false;
    }
    match action {
        Action::PathWrite(write) => {
            let agents = crate::project_state::project_agents_directory(workspace_root);
            is_within(&agents, &write.path)
        }
        _ => false,
    }
}

pub(super) fn headless_verdict_effect(
    action: &Action,
    prepared: &PreparedAction,
    harness_state_write: bool,
    verdict: VerdictKind,
    allow_mutations: bool,
    workspace_root: &Path,
) -> VerdictEffect {
    if verdict == VerdictKind::Ask || is_credential_boundary(action, prepared) {
        return VerdictEffect::AskUser;
    }
    if !allow_mutations {
        return mode_transform::verdict_effect(
            ApprovalMode::Manual,
            action,
            harness_state_write,
            VerdictKind::Allow,
        );
    }
    if matches!(action, Action::MemoryWrite(_)) || harness_state_write {
        return VerdictEffect::DowngradeToAsk;
    }
    match action {
        Action::PathWrite(write) => {
            let path = path_resolution::canonicalize_or_keep(&write.path);
            if is_within(workspace_root, &path) {
                VerdictEffect::Run
            } else {
                VerdictEffect::DowngradeToAsk
            }
        }
        Action::Command(_) => {
            let in_workspace = is_within(workspace_root, &prepared.working_directory)
                && match &prepared.grant_paths {
                    GrantPaths::Resolved(paths) => {
                        paths.iter().all(|path| is_within(workspace_root, path))
                    }
                    GrantPaths::NotApplicable => true,
                    GrantPaths::Unresolved => false,
                };
            if in_workspace {
                VerdictEffect::Run
            } else {
                VerdictEffect::DowngradeToAsk
            }
        }
        _ => mode_transform::verdict_effect(
            ApprovalMode::Manual,
            action,
            harness_state_write,
            VerdictKind::Allow,
        ),
    }
}

pub(super) fn is_credential_boundary(action: &Action, prepared: &PreparedAction) -> bool {
    let touches_auth_db = |path: &Path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "auth.db")
    };
    match action {
        Action::PathRead(read) => {
            let path = path_resolution::canonicalize_or_keep(&read.path);
            touches_auth_db(&path)
        }
        Action::PathWrite(write) => {
            let path = path_resolution::canonicalize_or_keep(&write.path);
            touches_auth_db(&path)
        }
        Action::Command(command) => {
            let resolved_auth = match &prepared.grant_paths {
                GrantPaths::Resolved(paths) => paths.iter().any(|path| touches_auth_db(path)),
                GrantPaths::NotApplicable | GrantPaths::Unresolved => false,
            };
            resolved_auth
                || command.command.contains("auth.db")
                || command.command.contains(".lh/auth")
        }
        _ => false,
    }
}
