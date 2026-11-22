use std::path::{Path, PathBuf};

use super::{
    action::Action, command_tokens::CommandTokens, grant_key::GrantKey, path_scope::is_within,
};

pub fn matches(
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
            if tokens.program != *program || !tokens.arguments.starts_with(arguments) {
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
        command_tokens::parse,
    };

    fn command(command: &str) -> Action {
        Action::Command(CommandAction {
            command: command.into(),
            working_directory: PathBuf::from("/work"),
            location: ExecutionLocation::Host,
        })
    }

    fn key(text: &str, paths: &[&str]) -> GrantKey {
        let tokens = parse(text).unwrap();
        let resolved: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        GrantKey::for_action(&command(text), Some(&tokens), &resolved).unwrap()
    }

    #[test]
    fn a_command_grant_matches_the_same_prefix_and_paths() {
        let tokens = parse("cat a.txt").unwrap();
        let grant = key("cat a.txt", &["/work/a.txt"]);
        assert!(matches(
            &grant,
            &command("cat a.txt"),
            Some(&tokens),
            &[PathBuf::from("/work/a.txt")],
            Path::new("/work")
        ));
        assert!(!matches(
            &grant,
            &command("cat a.txt b.txt"),
            Some(&parse("cat a.txt b.txt").unwrap()),
            &[PathBuf::from("/work/a.txt"), PathBuf::from("/work/b.txt")],
            Path::new("/work")
        ));
        let broad = GrantKey::Command {
            program: "cat".into(),
            arguments: vec!["a.txt".into()],
            path_scope: PathBuf::from("/work"),
        };
        assert!(matches(
            &broad,
            &command("cat a.txt b.txt"),
            Some(&parse("cat a.txt b.txt").unwrap()),
            &[PathBuf::from("/work/a.txt"), PathBuf::from("/work/b.txt")],
            Path::new("/work")
        ));
    }

    #[test]
    fn a_changed_program_prefix_or_path_is_reauthorized() {
        let grant = key("cat a.txt", &["/work/a.txt"]);
        assert!(!matches(
            &grant,
            &command("head a.txt"),
            Some(&parse("head a.txt").unwrap()),
            &[PathBuf::from("/work/a.txt")],
            Path::new("/work")
        ));
        assert!(!matches(
            &grant,
            &command("cat -n a.txt"),
            Some(&parse("cat -n a.txt").unwrap()),
            &[PathBuf::from("/work/a.txt")],
            Path::new("/work")
        ));
        assert!(!matches(
            &grant,
            &command("cat b.txt"),
            Some(&parse("cat b.txt").unwrap()),
            &[PathBuf::from("/work/b.txt")],
            Path::new("/work")
        ));
    }

    #[test]
    fn a_no_path_grant_is_scoped_to_its_working_directory() {
        let grant = key("git status", &[]);
        assert!(matches(
            &grant,
            &command("git status"),
            Some(&parse("git status").unwrap()),
            &[],
            Path::new("/work")
        ));
        assert!(!matches(
            &grant,
            &command("git status"),
            Some(&parse("git status").unwrap()),
            &[],
            Path::new("/other")
        ));
    }

    #[test]
    fn a_path_grant_covers_a_subtree() {
        let grant = GrantKey::Path {
            path: PathBuf::from("/work/src"),
        };
        let read = Action::PathRead(PathReadAction {
            path: PathBuf::from("/work/src/main.rs"),
            location: ExecutionLocation::Host,
        });
        let sibling = Action::PathRead(PathReadAction {
            path: PathBuf::from("/work/tests/main.rs"),
            location: ExecutionLocation::Host,
        });
        assert!(matches(&grant, &read, None, &[], Path::new("/work")));
        assert!(!matches(&grant, &sibling, None, &[], Path::new("/work")));
    }

    #[test]
    fn an_egress_grant_covers_one_host() {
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
        assert!(matches(&grant, &same, None, &[], Path::new("/work")));
        assert!(!matches(&grant, &other, None, &[], Path::new("/work")));
    }
}
