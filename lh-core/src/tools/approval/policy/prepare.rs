use std::path::{Path, PathBuf};

use crate::project_state::project_state_paths;
use crate::tools::approval::{
    action::Action,
    command_tokens::{self, CommandTokens},
    grant_key,
    mode::ApprovalMode,
    mode_transform::{self, VerdictEffect},
    path_resolution,
    path_scope::is_within,
    policy::{GateOutcome, command_paths::every_named_path},
    shell_kind::ShellKind,
    static_gate,
    verdict::VerdictKind,
};

pub(in crate::tools::approval) struct PreparedAction {
    pub(in crate::tools::approval) tokens: Option<CommandTokens>,
    pub(in crate::tools::approval) working_directory: PathBuf,
    pub(in crate::tools::approval) grant_paths: GrantPaths,
    pub(in crate::tools::approval) gate_outcome: GateOutcome,
}

pub(in crate::tools::approval) enum GrantPaths {
    NotApplicable,
    Resolved(Vec<PathBuf>),
    Unresolved,
}

pub(in crate::tools::approval) fn prepare(
    action: &Action,
    workspace_root: &Path,
    shell: ShellKind,
) -> PreparedAction {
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
            let gate_outcome = if is_readable_without_approval(workspace_root, &path) {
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

pub(in crate::tools::approval) fn static_gate_outcome(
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
        Some(paths)
            if paths
                .iter()
                .all(|path| is_readable_without_approval(workspace_root, path)) =>
        {
            GateOutcome::Allowlisted
        }
        _ => GateOutcome::NotAllowlisted,
    }
}

fn is_readable_without_approval(workspace_root: &Path, path: &Path) -> bool {
    is_within(workspace_root, path) || project_state_paths(workspace_root).is_saved_output(path)
}

pub(in crate::tools::approval) fn is_harness_state_write(action: &Action) -> bool {
    match action {
        Action::PathWrite(write) => {
            let roots = crate::project_state::current_user_state_roots();
            let target = path_resolution::canonicalize_or_keep(&write.path);
            roots
                .protected_directories()
                .iter()
                .any(|protected| is_within(protected, &target))
        }
        _ => false,
    }
}

pub(in crate::tools::approval) fn headless_verdict_effect(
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
        return VerdictEffect::AskUser;
    }
    match action {
        Action::PathWrite(write) => {
            let path = path_resolution::canonicalize_or_keep(&write.path);
            if is_within(workspace_root, &path) {
                VerdictEffect::Run
            } else {
                VerdictEffect::AskUser
            }
        }
        Action::Command(command) => {
            let in_workspace = is_within(workspace_root, &prepared.working_directory)
                && match &prepared.grant_paths {
                    GrantPaths::Resolved(paths) => {
                        paths.iter().all(|path| is_within(workspace_root, path))
                    }
                    GrantPaths::NotApplicable => true,
                    GrantPaths::Unresolved => {
                        every_named_path(&command.command, &prepared.working_directory, |path| {
                            is_readable_without_approval(workspace_root, path)
                        })
                    }
                };
            if in_workspace {
                VerdictEffect::Run
            } else {
                VerdictEffect::AskUser
            }
        }
        Action::McpToolCall(_) => VerdictEffect::Run,
        _ => mode_transform::verdict_effect(
            ApprovalMode::Manual,
            action,
            harness_state_write,
            VerdictKind::Allow,
        ),
    }
}

pub(in crate::tools::approval) fn is_credential_boundary(
    action: &Action,
    prepared: &PreparedAction,
) -> bool {
    let roots = crate::project_state::current_user_state_roots();
    let auth_db = path_resolution::canonicalize_or_keep(&roots.auth_db());
    let data_dir = path_resolution::canonicalize_or_keep(roots.data_dir());
    let touches_auth_db = |path: &Path| {
        let canonical = path_resolution::canonicalize_or_keep(path);
        canonical == auth_db
            || is_within(&auth_db, &canonical)
            || canonical
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name == "auth.db" && is_within(&data_dir, &canonical))
    };
    match action {
        Action::PathRead(read) => touches_auth_db(&read.path),
        Action::PathWrite(write) => touches_auth_db(&write.path),
        Action::Command(command) => match &prepared.grant_paths {
            GrantPaths::Resolved(paths) => paths.iter().any(|path| touches_auth_db(path)),
            GrantPaths::NotApplicable | GrantPaths::Unresolved => {
                command_touches_credential_path(&command.command, &auth_db, &data_dir)
            }
        },
        _ => false,
    }
}

fn command_touches_credential_path(command: &str, auth_db: &Path, data_dir: &Path) -> bool {
    let auth_text = auth_db.to_string_lossy();
    let data_text = data_dir.to_string_lossy();
    command.split_whitespace().any(|raw| {
        let token = raw.trim_matches(|ch: char| matches!(ch, '"' | '\'' | ';' | ',' | ')' | '('));
        if token.is_empty() {
            return false;
        }
        if token == auth_text.as_ref()
            || token.starts_with(data_text.as_ref()) && token.ends_with("auth.db")
        {
            return true;
        }
        let path = Path::new(token);
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == "auth.db")
            && (token == "auth.db"
                || is_within(data_dir, &path_resolution::canonicalize_or_keep(path)))
    })
}
