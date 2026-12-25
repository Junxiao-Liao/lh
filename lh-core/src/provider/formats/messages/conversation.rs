use serde_json::{Map, Value, json};

use crate::provider::{ModelCapabilities, ModelMessage, formats::format};

pub(super) fn conversation_json(
    messages: &[ModelMessage],
    capabilities: &ModelCapabilities,
) -> Vec<Value> {
    let mut output: Vec<Value> = Vec::new();
    let mut assistant_content: Vec<Value> = Vec::new();
    let flush_assistant = |output: &mut Vec<Value>, assistant_content: &mut Vec<Value>| {
        if !assistant_content.is_empty() {
            let content = std::mem::take(assistant_content);
            output.push(json!({ "role": "assistant", "content": content }));
        }
    };
    for message in messages {
        match message {
            ModelMessage::AssistantReasoning { blocks } => {
                for block in blocks {
                    if block.format != "messages" {
                        continue;
                    }
                    match block.kind.as_str() {
                        "thinking" => {
                            let mut entry = Map::new();
                            entry.insert("type".to_owned(), json!("thinking"));
                            entry.insert(
                                "thinking".to_owned(),
                                json!(block.text.as_deref().unwrap_or("")),
                            );
                            if let Some(signature) = &block.signature {
                                entry.insert("signature".to_owned(), json!(signature));
                            }
                            assistant_content.push(Value::Object(entry));
                        }
                        "redacted_thinking" => {
                            if let Some(data) = &block.data {
                                assistant_content.push(json!({
                                    "type": "redacted_thinking",
                                    "data": data,
                                }));
                            }
                        }
                        _ => {}
                    }
                }
            }
            ModelMessage::Assistant { text } if text.trim().is_empty() => {}
            ModelMessage::Assistant { text } => {
                assistant_content.push(json!({ "type": "text", "text": text }));
            }
            ModelMessage::AssistantToolCall { call } => {
                let input: Value = serde_json::from_str(&call.arguments).unwrap_or(json!({}));
                assistant_content.push(json!({
                    "type": "tool_use",
                    "id": call.call_id,
                    "name": call.tool_name,
                    "input": input,
                }));
            }
            ModelMessage::User { text } => {
                flush_assistant(&mut output, &mut assistant_content);
                output
                    .push(json!({ "role": "user", "content": [{ "type": "text", "text": text }] }));
            }
            ModelMessage::ToolResult {
                call_id,
                text,
                images,
            } => {
                flush_assistant(&mut output, &mut assistant_content);
                let content = if images.is_empty() {
                    json!(text)
                } else if !format::vision_enabled(capabilities) {
                    json!(format!("{text}\n\n{}", format::image_note()))
                } else {
                    let mut parts = vec![json!({ "type": "text", "text": text })];
                    for image in images {
                        parts.push(json!({
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": image.mime,
                                "data": base64::Engine::encode(
                                    &base64::engine::general_purpose::STANDARD,
                                    &image.bytes,
                                ),
                            },
                        }));
                    }
                    Value::Array(parts)
                };
                output.push(json!({
                    "role": "user",
                    "content": [{ "type": "tool_result", "tool_use_id": call_id, "content": content }],
                }));
            }
        }
    }
    flush_assistant(&mut output, &mut assistant_content);
    output
}
