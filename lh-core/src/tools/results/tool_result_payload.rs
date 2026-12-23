use super::tool_result::ToolResult;

pub(crate) fn tool_result_payload(result: &ToolResult) -> Result<String, serde_json::Error> {
    serde_json::to_string(result)
}

pub(crate) fn payload_tool_result(payload: &str) -> Result<ToolResult, serde_json::Error> {
    serde_json::from_str(payload)
}
