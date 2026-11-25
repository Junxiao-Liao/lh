use std::path::{Path, PathBuf};

use super::{
    action::Action, command_tokens::CommandTokens, grant_key::GrantKey, path_scope::is_within,
    shell_kind::ShellKind,
};

pub fn matches_for(
    shell: ShellKind,
    key: &GrantKey,
    action: &Action,
    tokens: Option<&CommandTokens>,
    resolved_paths: &[PathBuf],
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
            let Some(tokens) = tokens else {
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
        (GrantKey::WorkflowScript { digest }, Action::WorkflowScript(script)) => {
            digest == &script.digest
        }
        (GrantKey::WorkflowFanout, Action::WorkflowFanout(_)) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::tools::approval::{
        action::{CommandAction, EgressAction, ExecutionLocation, PathReadAction},
        command_tokens::parse_for,
    };

    fn abs(suffix: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!("C:\\{}", suffix.replace('/', "\\")))
        } else {
            PathBuf::from(format!("/{suffix}"))
        }
    }

    fn command(command: &str) -> Action {
        Action::Command(CommandAction {
            command: command.into(),
            working_directory: abs("work"),
            location: ExecutionLocation::Host,
        })
    }

    fn key(text: &str, paths: &[&str]) -> GrantKey {
        let tokens = parse_for(ShellKind::Bash, text).unwrap();
        let resolved: Vec<PathBuf> = paths.iter().map(|path| abs(path)).collect();
        GrantKey::for_action(&command(text), Some(&tokens), &resolved).unwrap()
    }

    #[test]
    fn a_command_grant_matches_the_same_prefix_and_paths() {
        let work = abs("work");
        let a_txt = abs("work/a.txt");
        let b_txt = abs("work/b.txt");
        let tokens = parse_for(ShellKind::Bash, "cat a.txt").unwrap();
        let grant = key("cat a.txt", &["work/a.txt"]);
        assert!(matches_for(
            ShellKind::Bash,
            &grant,
            &command("cat a.txt"),
            Some(&tokens),
            std::slice::from_ref(&a_txt),
            &work
        ));
        assert!(!matches_for(
            ShellKind::Bash,
            &grant,
            &command("cat a.txt b.txt"),
            Some(&parse_for(ShellKind::Bash, "cat a.txt b.txt").unwrap()),
            &[a_txt.clone(), b_txt.clone()],
            &work
        ));
        let broad = GrantKey::Command {
            program: "cat".into(),
            arguments: vec!["a.txt".into()],
            path_scope: work.clone(),
        };
        assert!(matches_for(
            ShellKind::Bash,
            &broad,
            &command("cat a.txt b.txt"),
            Some(&parse_for(ShellKind::Bash, "cat a.txt b.txt").unwrap()),
            &[a_txt, b_txt],
            &work
        ));
    }

    #[test]
    fn a_changed_program_prefix_or_path_is_reauthorized() {
        let work = abs("work");
        let a_txt = abs("work/a.txt");
        let b_txt = abs("work/b.txt");
        let grant = key("cat a.txt", &["work/a.txt"]);
        assert!(!matches_for(
            ShellKind::Bash,
            &grant,
            &command("head a.txt"),
            Some(&parse_for(ShellKind::Bash, "head a.txt").unwrap()),
            std::slice::from_ref(&a_txt),
            &work
        ));
        assert!(!matches_for(
            ShellKind::Bash,
            &grant,
            &command("cat -n a.txt"),
            Some(&parse_for(ShellKind::Bash, "cat -n a.txt").unwrap()),
            &[a_txt],
            &work
        ));
        assert!(!matches_for(
            ShellKind::Bash,
            &grant,
            &command("cat b.txt"),
            Some(&parse_for(ShellKind::Bash, "cat b.txt").unwrap()),
            &[b_txt],
            &work
        ));
    }

    #[test]
    fn a_no_path_grant_is_scoped_to_its_working_directory() {
        let work = abs("work");
        let other = abs("other");
        let grant = key("git status", &[]);
        assert!(matches_for(
            ShellKind::Bash,
            &grant,
            &command("git status"),
            Some(&parse_for(ShellKind::Bash, "git status").unwrap()),
            &[],
            &work
        ));
        assert!(!matches_for(
            ShellKind::Bash,
            &grant,
            &command("git status"),
            Some(&parse_for(ShellKind::Bash, "git status").unwrap()),
            &[],
            &other
        ));
    }

    #[test]
    fn powershell_command_grants_match_programs_case_insensitively() {
        let work = abs("work");
        let grant = GrantKey::Command {
            program: "New-Item".into(),
            arguments: vec!["marker.txt".into()],
            path_scope: work.clone(),
        };
        let tokens = parse_for(ShellKind::PowerShell, "new-item marker.txt").unwrap();
        assert!(matches_for(
            ShellKind::PowerShell,
            &grant,
            &command("new-item marker.txt"),
            Some(&tokens),
            &[abs("work/marker.txt")],
            &work
        ));
        assert!(!matches_for(
            ShellKind::Bash,
            &grant,
            &command("new-item marker.txt"),
            Some(&tokens),
            &[abs("work/marker.txt")],
            &work
        ));
    }

    #[test]
    fn a_path_grant_covers_a_subtree() {
        let work = abs("work");
        let grant = GrantKey::Path {
            path: abs("work/src"),
        };
        let read = Action::PathRead(PathReadAction {
            path: abs("work/src/main.rs"),
            location: ExecutionLocation::Host,
        });
        let sibling = Action::PathRead(PathReadAction {
            path: abs("work/tests/main.rs"),
            location: ExecutionLocation::Host,
        });
        assert!(matches_for(ShellKind::Bash, &grant, &read, None, &[], &work));
        assert!(!matches_for(ShellKind::Bash, &grant, &sibling, None, &[], &work));
    }

    #[test]
    fn an_egress_grant_covers_one_host() {
        let work = abs("work");
        let grant = GrantKey::Egress {
            host: "example.com".into(),
        };
        let same = Action::Egress(EgressAction {
            host: "EXAMPLE.com".into(),
            location: ExecutionLocation::Host,
        });
        let other = Action::Egress(EgressAction {
            host: "other.com".into(),
            location: ExecutionLocation::Host,
        });
        assert!(matches_for(ShellKind::Bash, &grant, &same, None, &[], &work));
        assert!(!matches_for(ShellKind::Bash, &grant, &other, None, &[], &work));
    }
}
