use crate::provider::ToolCall;

pub(crate) fn tool_call_payload(call: &ToolCall) -> Result<String, serde_json::Error> {
    serde_json::to_string(call)
}

pub(crate) fn payload_tool_call(payload: &str) -> Result<ToolCall, serde_json::Error> {
    serde_json::from_str(payload)
}
