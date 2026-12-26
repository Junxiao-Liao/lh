use serde_json::{Value, json};

use super::MockTurnReply;

pub fn claude_text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

pub fn claude_thinking(signature: &str) -> Value {
    json!({ "type": "thinking", "thinking": "considering", "signature": signature })
}

pub fn claude_tool_use(id: &str, name: &str, input: &Value) -> Value {
    json!({ "type": "tool_use", "id": id, "name": name, "input": input })
}

pub fn claude_reply(input_tokens: u64, blocks: &[Value]) -> MockTurnReply {
    reply_with_end(input_tokens, blocks, &json!({}))
}

pub fn claude_reply_stopped_by(
    input_tokens: u64,
    blocks: &[Value],
    stop_reason: &str,
) -> MockTurnReply {
    reply_with_end(input_tokens, blocks, &json!({ "stop_reason": stop_reason }))
}

fn reply_with_end(input_tokens: u64, blocks: &[Value], end_delta: &Value) -> MockTurnReply {
    let start = json!({ "type": "message_start", "message": { "usage": { "input_tokens": input_tokens } } });
    let end = [
        json!({ "type": "message_delta", "delta": end_delta, "usage": { "output_tokens": 10 } }),
        json!({ "type": "message_stop" }),
    ];
    let frames = std::iter::once(start)
        .chain(
            blocks
                .iter()
                .enumerate()
                .flat_map(|(index, block)| block_frames(index, block)),
        )
        .chain(end);
    MockTurnReply::Raw {
        content_type: "text/event-stream",
        payload: frames.map(|frame| format!("data: {frame}\n\n")).collect(),
    }
}

fn block_frames(index: usize, block: &Value) -> [Value; 2] {
    let started = match block["type"].as_str() {
        Some("tool_use") => {
            json!({ "type": "tool_use", "id": block["id"], "name": block["name"] })
        }
        Some("thinking") => json!({ "type": "thinking", "thinking": "", "signature": "" }),
        _ => json!({ "type": "text", "text": "" }),
    };
    let mut delta = block.clone();
    if block["type"] == "tool_use" {
        delta = json!({ "partial_json": block["input"].to_string() });
    }
    [
        json!({ "type": "content_block_start", "index": index, "content_block": started }),
        json!({ "type": "content_block_delta", "index": index, "delta": delta }),
    ]
}

pub fn claude_refuses_replayed_thinking() -> MockTurnReply {
    MockTurnReply::Status {
        status: 400,
        content_type: "application/json",
        body: json!({
            "type": "error",
            "error": {
                "type": "invalid_request_error",
                "message": "messages.1.content.0: Invalid `signature` in `thinking` block. The block is bound to a different conversation."
            }
        })
        .to_string(),
    }
}
