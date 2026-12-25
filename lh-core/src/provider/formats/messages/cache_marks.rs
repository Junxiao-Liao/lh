use serde_json::{Value, json};

pub(super) fn mark_last(blocks: &mut [Value]) {
    if let Some(block) = blocks.iter_mut().rev().find(|block| may_be_marked(block))
        && let Some(fields) = block.as_object_mut()
    {
        fields.insert("cache_control".to_owned(), json!({ "type": "ephemeral" }));
    }
}

pub(super) fn mark_turn_ends(messages: &mut [Value]) {
    let before_last_reply = messages
        .iter()
        .rposition(|message| message["role"] == "assistant")
        .and_then(|reply| reply.checked_sub(1));
    let ends = [before_last_reply, messages.len().checked_sub(1)];
    for end in ends.into_iter().flatten() {
        if let Some(blocks) = messages
            .get_mut(end)
            .and_then(|message| message["content"].as_array_mut())
        {
            mark_last(blocks);
        }
    }
}

fn may_be_marked(block: &Value) -> bool {
    !matches!(
        block["type"].as_str(),
        Some("thinking" | "redacted_thinking")
    )
}
