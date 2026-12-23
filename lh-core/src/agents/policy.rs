use crate::{session_events::ChildAccess, tools::ToolPolicy};

pub(super) const POLICY_REVISION: &str = "1";

pub(crate) fn tool_policy(access: ChildAccess) -> ToolPolicy {
    match access {
        ChildAccess::ReadOnly => ToolPolicy::ReadOnly,
        ChildAccess::Write => ToolPolicy::Normal,
    }
}
