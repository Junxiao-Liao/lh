use crate::tools::approval::{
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
    Headless {
        allow_mutations: bool,
    },
}

pub(crate) fn denial(
    policy: ToolPolicy,
    action: &Action,
    gate_outcome: GateOutcome,
) -> Option<&'static str> {
    if !matches!(policy, ToolPolicy::ReadOnly) {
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
        | Action::DynamicWorkflowScript(_)
        | Action::DynamicWorkflowFanout(_) => Some(CHILD_POLICY_DELEGATION),
        Action::PathRead(_) | Action::Egress(_) => None,
        Action::McpToolCall(call) => {
            if call.read_only_hint {
                None
            } else {
                Some(CHILD_POLICY_DELEGATION)
            }
        }
    }
}
