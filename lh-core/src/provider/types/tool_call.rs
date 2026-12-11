use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolCall {
    pub call_id: String,
    pub tool_name: String,
    pub arguments: String,
}

impl ToolCall {
    pub(crate) fn has_json_arguments(&self) -> bool {
        serde_json::from_str::<serde_json::Value>(&self.arguments).is_ok()
    }

    pub(crate) fn replay_arguments(&self) -> &str {
        if self.has_json_arguments() {
            &self.arguments
        } else {
            "{}"
        }
    }
}
