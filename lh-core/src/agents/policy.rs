use crate::{session_events::ChildAccess, tools::ToolPolicy};

pub const POLICY_REVISION: &str = "1";

pub fn tool_policy(access: ChildAccess) -> ToolPolicy {
    match access {
        ChildAccess::ReadOnly => ToolPolicy::ReadOnly,
        ChildAccess::Write => ToolPolicy::Normal,
    }
}
