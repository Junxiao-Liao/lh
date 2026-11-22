//! The child tool policy derived from an agent's access. The revision is
//! code-owned: changing a built-in's policy bumps it, invalidating stored
//! write-spawn grants keyed by the old revision.

use crate::{session_events::ChildAccess, tools::ToolPolicy};

pub const POLICY_REVISION: &str = "1";

pub fn tool_policy(access: ChildAccess) -> ToolPolicy {
    match access {
        ChildAccess::ReadOnly => ToolPolicy::ReadOnly,
        ChildAccess::Write => ToolPolicy::Normal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_maps_to_policy() {
        assert_eq!(tool_policy(ChildAccess::ReadOnly), ToolPolicy::ReadOnly);
        assert_eq!(tool_policy(ChildAccess::Write), ToolPolicy::Normal);
    }
}