//! The per-mode transform over the gate's verdict path. Pure: the gate
//! gathers the facts (action, location, harness-state) and applies the rules
//! here at its decision points. The static read-only gate runs before any
//! transform and is unchanged in every mode.

use super::{
    action::{Action, ExecutionLocation},
    mode::ApprovalMode,
    verdict::VerdictKind,
};

/// What the mode does with the stored-grant and reviewer path for an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Coverage {
    /// The mode itself authorizes the action: no grant lookup, no reviewer.
    RunUnreviewed,
    /// The ordinary path: stored grants, then the reviewer, then the user.
    ConsultGrants,
    /// The ordinary path without stored grants (manual).
    IgnoreGrants,
}

pub(super) fn coverage(
    mode: ApprovalMode,
    action: &Action,
    harness_state_write: bool,
) -> Coverage {
    match mode {
        ApprovalMode::Manual => Coverage::IgnoreGrants,
        ApprovalMode::Yolo => Coverage::RunUnreviewed,
        ApprovalMode::AllowEdits => match action {
            Action::PathWrite(_) if !harness_state_write => Coverage::RunUnreviewed,
            _ => Coverage::ConsultGrants,
        },
        ApprovalMode::Auto => Coverage::ConsultGrants,
        ApprovalMode::MoreAuto => match action {
            Action::Command(_) | Action::PathWrite(_)
                if action.location() == ExecutionLocation::Sandbox
                    && !harness_state_write =>
            {
                Coverage::RunUnreviewed
            }
            _ => Coverage::ConsultGrants,
        },
    }
}

/// What the mode does with a reviewer verdict. Memory writes and harness-state
/// writes keep their escalation in every mode: a reviewer `ask` always prompts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum VerdictEffect {
    Run,
    AskUser,
    /// Manual downgrades a reviewer `allow` on a mutation to a user prompt.
    DowngradeToAsk,
}

pub(super) fn verdict_effect(
    mode: ApprovalMode,
    action: &Action,
    harness_state_write: bool,
    verdict: VerdictKind,
) -> VerdictEffect {
    if matches!(action, Action::MemoryWrite(_)) || harness_state_write {
        return match (mode, verdict) {
            (ApprovalMode::Manual, VerdictKind::Allow) => VerdictEffect::DowngradeToAsk,
            (_, VerdictKind::Allow) => VerdictEffect::Run,
            (_, VerdictKind::Ask) => VerdictEffect::AskUser,
        };
    }
    let mutation = matches!(
        action,
        Action::Command(_)
            | Action::PathWrite(_)
            | Action::SubagentSpawn(_)
            | Action::SubagentWrite(_)
            | Action::WorkflowScript(_)
            | Action::WorkflowFanout(_)
            | Action::ExternalPermission(_)
    );
    match mode {
        ApprovalMode::Yolo => VerdictEffect::Run,
        ApprovalMode::Manual if mutation => match verdict {
            VerdictKind::Allow => VerdictEffect::DowngradeToAsk,
            VerdictKind::Ask => VerdictEffect::AskUser,
        },
        ApprovalMode::Auto if mutation => VerdictEffect::Run,
        _ => match verdict {
            VerdictKind::Allow => VerdictEffect::Run,
            VerdictKind::Ask => VerdictEffect::AskUser,
        },
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::path::PathBuf;

    use super::{
        super::action::{CommandAction, EgressAction, MemoryWriteAction, PathReadAction, PathWriteAction},
        *,
    };

    fn guest_command() -> Action {
        Action::Command(CommandAction {
            command: "make build".to_owned(),
            working_directory: PathBuf::from("/work"),
            location: ExecutionLocation::Sandbox,
        })
    }

    fn host_command() -> Action {
        Action::Command(CommandAction {
            command: "make build".to_owned(),
            working_directory: PathBuf::from("/work"),
            location: ExecutionLocation::Host,
        })
    }

    fn guest_write() -> Action {
        Action::PathWrite(PathWriteAction {
            path: PathBuf::from("/work/file"),
            location: ExecutionLocation::Sandbox,
        })
    }

    fn memory_write() -> Action {
        Action::MemoryWrite(MemoryWriteAction {
            path: PathBuf::from("/work/.agents/memory/entries/a.md"),
            entry_text: "entry".to_owned(),
        })
    }

    #[test]
    fn manual_ignores_grants_and_downgrades_a_reviewer_allow_on_mutations() {
        assert_eq!(
            coverage(ApprovalMode::Manual, &guest_command(), false),
            Coverage::IgnoreGrants
        );
        assert_eq!(
            verdict_effect(ApprovalMode::Manual, &guest_command(), false, VerdictKind::Allow),
            VerdictEffect::DowngradeToAsk
        );
        assert_eq!(
            verdict_effect(ApprovalMode::Manual, &guest_command(), false, VerdictKind::Ask),
            VerdictEffect::AskUser
        );
    }

    #[test]
    fn allow_edits_runs_writes_unreviewed_but_still_reviews_commands() {
        assert_eq!(
            coverage(ApprovalMode::AllowEdits, &guest_write(), false),
            Coverage::RunUnreviewed
        );
        assert_eq!(
            coverage(ApprovalMode::AllowEdits, &guest_command(), false),
            Coverage::ConsultGrants
        );
        assert_eq!(
            coverage(ApprovalMode::AllowEdits, &guest_write(), true),
            Coverage::ConsultGrants
        );
    }

    #[test]
    fn auto_runs_mutations_on_either_verdict_but_egress_ask_still_prompts() {
        for kind in [VerdictKind::Allow, VerdictKind::Ask] {
            assert_eq!(
                verdict_effect(ApprovalMode::Auto, &guest_command(), false, kind),
                VerdictEffect::Run
            );
        }
        let egress = Action::Egress(EgressAction {
            host: "example.com".to_owned(),
            location: ExecutionLocation::Sandbox,
        });
        assert_eq!(
            verdict_effect(ApprovalMode::Auto, &egress, false, VerdictKind::Ask),
            VerdictEffect::AskUser
        );
    }

    #[test]
    fn more_auto_covers_guest_mutations_only() {
        assert_eq!(
            coverage(ApprovalMode::MoreAuto, &guest_command(), false),
            Coverage::RunUnreviewed
        );
        assert_eq!(
            coverage(ApprovalMode::MoreAuto, &guest_write(), false),
            Coverage::RunUnreviewed
        );
        assert_eq!(
            coverage(ApprovalMode::MoreAuto, &host_command(), false),
            Coverage::ConsultGrants
        );
        assert_eq!(
            coverage(ApprovalMode::MoreAuto, &guest_write(), true),
            Coverage::ConsultGrants
        );
    }

    #[test]
    fn yolo_covers_every_action_kind_unreviewed_in_both_locations() {
        let actions = [
            guest_command(),
            host_command(),
            guest_write(),
            Action::PathRead(PathReadAction {
                path: PathBuf::from("/etc/hosts"),
                location: ExecutionLocation::Host,
            }),
            Action::Egress(EgressAction {
                host: "example.com".to_owned(),
                location: ExecutionLocation::Sandbox,
            }),
            memory_write(),
            Action::ExternalPermission(super::super::action::ExternalPermissionAction {
                agent: "codex".to_owned(),
                child_id: crate::store::SessionId::new("c-1").unwrap(),
                title: "run a command".to_owned(),
                description: "fixture".to_owned(),
            }),
        ];
        for action in actions {
            for harness_state_write in [false, true] {
                assert_eq!(
                    coverage(ApprovalMode::Yolo, &action, harness_state_write),
                    Coverage::RunUnreviewed
                );
            }
        }
    }

    #[test]
    fn a_harness_state_write_escalates_in_every_mode() {
        for mode in [
            ApprovalMode::Manual,
            ApprovalMode::AllowEdits,
            ApprovalMode::Auto,
            ApprovalMode::MoreAuto,
        ] {
            assert_eq!(
                verdict_effect(mode, &guest_write(), true, VerdictKind::Ask),
                VerdictEffect::AskUser
            );
        }
        assert_eq!(
            verdict_effect(ApprovalMode::Auto, &guest_write(), true, VerdictKind::Allow),
            VerdictEffect::Run
        );
    }

    #[test]
    fn a_memory_write_escalates_once_in_every_mode() {
        for mode in [
            ApprovalMode::Manual,
            ApprovalMode::AllowEdits,
            ApprovalMode::Auto,
            ApprovalMode::MoreAuto,
        ] {
            assert_eq!(
                verdict_effect(mode, &memory_write(), false, VerdictKind::Ask),
                VerdictEffect::AskUser
            );
        }
        assert_eq!(
            verdict_effect(ApprovalMode::Auto, &memory_write(), false, VerdictKind::Allow),
            VerdictEffect::Run
        );
        assert_eq!(
            verdict_effect(ApprovalMode::Manual, &memory_write(), false, VerdictKind::Allow),
            VerdictEffect::DowngradeToAsk
        );
    }
}