use crate::tools::approval::{
    action::{Action, ExecutionLocation},
    mode::ApprovalMode,
    verdict::VerdictKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::tools::approval) enum Coverage {
    RunUnreviewed,
    ConsultGrants,
    IgnoreGrants,
}

pub(in crate::tools::approval) fn coverage(
    mode: ApprovalMode,
    action: &Action,
    harness_state_write: bool,
) -> Coverage {
    match mode {
        ApprovalMode::Manual => Coverage::IgnoreGrants,
        ApprovalMode::Yolo => {
            if harness_state_write {
                Coverage::IgnoreGrants
            } else {
                Coverage::RunUnreviewed
            }
        }
        ApprovalMode::AllowEdits => match action {
            Action::PathWrite(_) if !harness_state_write => Coverage::RunUnreviewed,
            _ => Coverage::ConsultGrants,
        },
        ApprovalMode::Auto => Coverage::ConsultGrants,
        ApprovalMode::MoreAuto => match action {
            Action::Command(_) if action.location() == ExecutionLocation::Sandbox => {
                Coverage::RunUnreviewed
            }
            Action::PathWrite(_) if !harness_state_write => Coverage::RunUnreviewed,
            _ => Coverage::ConsultGrants,
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::tools::approval) enum VerdictEffect {
    Run,
    AskUser,
    DowngradeToAsk,
}

pub(in crate::tools::approval) fn verdict_effect(
    mode: ApprovalMode,
    action: &Action,
    harness_state_write: bool,
    verdict: VerdictKind,
) -> VerdictEffect {
    if harness_state_write {
        return match verdict {
            VerdictKind::Allow => VerdictEffect::DowngradeToAsk,
            VerdictKind::Ask => VerdictEffect::AskUser,
        };
    }
    if matches!(action, Action::MemoryWrite(_)) {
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
            | Action::DynamicWorkflowScript(_)
            | Action::DynamicWorkflowFanout(_)
    ) || matches!(action, Action::McpToolCall(call) if !call.read_only_hint);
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
