//! The child tool policy: read-only enforcement lives in the gate, before any
//! mode transform, so neither the reviewer, a stored grant nor yolo can widen
//! a read-only child. Missing policy fails closed at assembly: a child gate
//! is always built with an explicit policy.

use super::{
    action::Action,
    policy::GateOutcome,
    strings::{
        CHILD_POLICY_COMMAND, CHILD_POLICY_DELEGATION, CHILD_POLICY_MEMORY, CHILD_POLICY_WRITE,
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolPolicy {
    #[default]
    Normal,
    ReadOnly,
}

/// The denial reason when the policy forbids the action outright. A read-only
/// child's command must be proven read-only and workspace-confined by the
/// static gate; everything else that mutates or delegates is denied. Reads
/// and egress keep their ordinary approval path.
pub(crate) fn denial(
    policy: ToolPolicy,
    action: &Action,
    gate_outcome: GateOutcome,
) -> Option<&'static str> {
    if policy == ToolPolicy::Normal {
        return None;
    }
    match action {
        Action::Command(_) => {
            if gate_outcome == GateOutcome::Allowlisted {
                None
            } else {
                Some(CHILD_POLICY_COMMAND)
            }
        }
        Action::PathWrite(_) => Some(CHILD_POLICY_WRITE),
        Action::MemoryWrite(_) => Some(CHILD_POLICY_MEMORY),
        Action::SubagentSpawn(_)
        | Action::SubagentWrite(_)
        | Action::WorkflowScript(_)
        | Action::WorkflowFanout(_)
        | Action::ExternalPermission(_) => Some(CHILD_POLICY_DELEGATION),
        Action::PathRead(_) | Action::Egress(_) => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::path::PathBuf;

    use super::{
        super::action::{
            CommandAction, EgressAction, ExecutionLocation, MemoryWriteAction, PathReadAction,
            PathWriteAction, SubagentSpawnAction,
        },
        *,
    };

    fn command() -> Action {
        Action::Command(CommandAction {
            command: "ls".into(),
            working_directory: PathBuf::from("/work"),
            location: ExecutionLocation::Host,
        })
    }

    #[test]
    fn the_normal_policy_denies_nothing() {
        assert_eq!(denial(ToolPolicy::Normal, &command(), GateOutcome::NotAllowlisted), None);
    }

    #[test]
    fn a_read_only_command_needs_the_static_gate() {
        assert_eq!(denial(ToolPolicy::ReadOnly, &command(), GateOutcome::Allowlisted), None);
        assert!(denial(ToolPolicy::ReadOnly, &command(), GateOutcome::NotAllowlisted).is_some());
    }

    #[test]
    fn writes_memory_and_delegation_are_denied() {
        let write = Action::PathWrite(PathWriteAction {
            path: PathBuf::from("/work/file"),
            location: ExecutionLocation::Host,
        });
        let memory = Action::MemoryWrite(MemoryWriteAction {
            path: PathBuf::from("/work/.agents/memory/entries/a.md"),
            entry_text: "entry".into(),
        });
        let spawn = Action::SubagentSpawn(SubagentSpawnAction {
            agent: "explore".into(),
            model: "stub/model".into(),
            task_label: "survey".into(),
        });
        for action in [write, memory, spawn] {
            assert!(denial(ToolPolicy::ReadOnly, &action, GateOutcome::Allowlisted).is_some());
        }
    }

    #[test]
    fn reads_and_egress_keep_the_ordinary_path() {
        let read = Action::PathRead(PathReadAction {
            path: PathBuf::from("/work/file"),
            location: ExecutionLocation::Host,
        });
        let egress = Action::Egress(EgressAction {
            host: "example.com".into(),
            location: ExecutionLocation::Host,
        });
        assert_eq!(denial(ToolPolicy::ReadOnly, &read, GateOutcome::NotAllowlisted), None);
        assert_eq!(denial(ToolPolicy::ReadOnly, &egress, GateOutcome::NotAllowlisted), None);
    }
}