use crate::provider::ToolCall;

pub fn tool_call_payload(call: &ToolCall) -> Result<String, serde_json::Error> {
    serde_json::to_string(call)
}

pub fn payload_tool_call(payload: &str) -> Result<ToolCall, serde_json::Error> {
    serde_json::from_str(payload)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn call() -> ToolCall {
        ToolCall {
            call_id: "call-1".into(),
            tool_name: "bash".into(),
            arguments: r#"{"command":"ls"}"#.into(),
        }
    }

    #[test]
    fn a_call_round_trips_through_its_payload() {
        let payload = tool_call_payload(&call()).unwrap();
        assert_eq!(
            payload,
            r#"{"call_id":"call-1","tool_name":"bash","arguments":"{\"command\":\"ls\"}"}"#
        );
        assert_eq!(payload_tool_call(&payload).unwrap(), call());
    }

    #[test]
    fn unknown_key_is_refused() {
        let payload = r#"{"call_id":"call-1","tool_name":"bash","arguments":"{}","surprise":1}"#;
        assert!(payload_tool_call(payload).is_err());
    }

    #[test]
    fn missing_key_is_refused() {
        let payload = r#"{"call_id":"call-1","tool_name":"bash"}"#;
        assert!(payload_tool_call(payload).is_err());
    }
}
