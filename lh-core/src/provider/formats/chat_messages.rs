use std::{iter::Peekable, slice::Iter};

use serde_json::{Map, Value, json};

use super::chat_reasoning::{REASONING_TEXT, replay_fields};
use crate::provider::{ModelCapabilities, ModelMessage, ToolCall};

pub(super) fn build(messages: &[ModelMessage], caps: &ModelCapabilities) -> Vec<Value> {
    let mut output = Vec::with_capacity(messages.len());
    let mut messages = messages.iter().peekable();
    while let Some(message) = messages.next() {
        match message {
            ModelMessage::AssistantReasoning { blocks } => {
                if let Some((block, fields)) = blocks
                    .iter()
                    .find_map(|block| replay_fields(block).map(|fields| (block, fields)))
                {
                    append_reasoning_message(
                        &mut messages,
                        &mut output,
                        caps,
                        &block.tool_call_ids,
                        fields,
                    );
                }
            }
            message => output.extend(message_json(message, caps)),
        }
    }
    if caps.expects_reasoning_text {
        output.iter_mut().for_each(add_missing_reasoning_text);
    }
    output
}

fn add_missing_reasoning_text(message: &mut Value) {
    if message.get("role").and_then(Value::as_str) == Some("assistant")
        && let Some(message) = message.as_object_mut()
    {
        message
            .entry(REASONING_TEXT)
            .or_insert_with(|| Value::String(String::new()));
    }
}

fn append_reasoning_message(
    messages: &mut Peekable<Iter<'_, ModelMessage>>,
    output: &mut Vec<Value>,
    caps: &ModelCapabilities,
    call_ids: &[String],
    mut fields: Map<String, Value>,
) {
    let content = if matches!(messages.peek(), Some(ModelMessage::Assistant { .. })) {
        match messages.next() {
            Some(ModelMessage::Assistant { text }) => Some(text),
            _ => None,
        }
    } else {
        None
    };
    let mut calls = Vec::new();
    let mut results = Vec::new();
    for id in call_ids {
        if !matches!(messages.peek(), Some(ModelMessage::AssistantToolCall { call }) if call.call_id == *id)
        {
            break;
        }
        if let Some(ModelMessage::AssistantToolCall { call }) = messages.next() {
            calls.push(tool_call_value(call));
        }
        if !matches!(messages.peek(), Some(ModelMessage::ToolResult { call_id, .. }) if call_id == id)
        {
            break;
        }
        if let Some(result) = messages
            .next()
            .and_then(|result| message_json(result, caps))
        {
            results.push(result);
        }
    }
    if content.is_none() && calls.is_empty() {
        return;
    }
    fields.insert("role".to_owned(), json!("assistant"));
    fields.insert("content".to_owned(), json!(content));
    if !calls.is_empty() {
        fields.insert("tool_calls".to_owned(), Value::Array(calls));
    }
    output.push(Value::Object(fields));
    output.extend(results);
}

fn tool_call_value(call: &ToolCall) -> Value {
    json!({
        "id": call.call_id,
        "type": "function",
        "function": { "name": call.tool_name, "arguments": call.replay_arguments() },
    })
}

fn message_json(message: &ModelMessage, capabilities: &ModelCapabilities) -> Option<Value> {
    use crate::provider::ModelMessage::*;
    match message {
        User { text } => Some(json!({ "role": "user", "content": text })),
        Assistant { text } => Some(json!({ "role": "assistant", "content": text })),
        AssistantReasoning { .. } => None,
        AssistantToolCall { call } => Some(json!({
            "role": "assistant",
            "content": Value::Null,
            "tool_calls": [tool_call_value(call)],
        })),
        ToolResult {
            call_id,
            text,
            images,
        } => {
            if images.is_empty() {
                return Some(json!({ "role": "tool", "tool_call_id": call_id, "content": text }));
            }
            if !super::format::vision_enabled(capabilities) {
                let noted = format!("{text}\n\n{}", super::format::image_note());
                return Some(json!({ "role": "tool", "tool_call_id": call_id, "content": noted }));
            }
            let mut parts = vec![json!({ "type": "text", "text": text })];
            for image in images {
                parts.push(json!({
                    "type": "image_url",
                    "image_url": { "url": super::format::data_url(image) },
                }));
            }
            Some(json!({ "role": "tool", "tool_call_id": call_id, "content": parts }))
        }
    }
}
