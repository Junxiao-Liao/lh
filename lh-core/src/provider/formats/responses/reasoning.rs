use serde_json::{Map, Value, json};

use crate::provider::ReasoningBlock;

pub(super) const REASONING_ITEM_KIND: &str = "reasoning_item";
pub(super) const LEGACY_REASONING_KIND: &str = "reasoning";

#[derive(Default)]
pub(super) struct StreamedReasoning {
    pub(super) id: Option<String>,
    pub(super) summary_text: String,
    pub(super) content_text: String,
    pub(super) needs_summary_separator: bool,
    pub(super) emitted_summary: bool,
    pub(super) emitted_thinking: bool,
}

pub(super) fn extract_message_texts(item: &Value) -> Vec<String> {
    item.get("content")
        .and_then(Value::as_array)
        .map_or_default(|content| {
            content
                .iter()
                .filter_map(|part| match part.get("type").and_then(Value::as_str) {
                    Some("output_text") => {
                        part.get("text").and_then(Value::as_str).map(str::to_owned)
                    }
                    Some("refusal") => part
                        .get("refusal")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    _ => None,
                })
                .collect()
        })
}

pub(super) fn extract_summary_entries(item: &Value) -> (Vec<Value>, Option<String>) {
    let entries: Vec<Value> = item
        .get("summary")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|entry| {
                    let text = entry.get("text").and_then(Value::as_str)?;
                    if text.is_empty() {
                        return None;
                    }
                    let kind = entry
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("summary_text");
                    Some(json!({ "type": kind, "text": text }))
                })
                .collect()
        });
    let joined = entries
        .iter()
        .filter_map(|entry| entry.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n\n");
    let text = (!joined.is_empty()).then_some(joined);
    (entries, text)
}

pub(super) fn extract_content_entries(item: &Value) -> (Vec<Value>, Option<String>) {
    let entries: Vec<Value> = item
        .get("content")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|entry| {
                    let text = entry.get("text").and_then(Value::as_str)?;
                    if text.is_empty() {
                        return None;
                    }
                    let kind = entry
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("reasoning_text");
                    Some(json!({ "type": kind, "text": text }))
                })
                .collect()
        });
    let joined = entries
        .iter()
        .filter_map(|entry| entry.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n\n");
    let text = (!joined.is_empty()).then_some(joined);
    (entries, text)
}

pub(super) fn build_reasoning_block(
    format_name: &str,
    item: &Value,
    streamed: Option<StreamedReasoning>,
) -> Option<ReasoningBlock> {
    let (mut summary_entries, mut summary_text) = extract_summary_entries(item);
    let (mut content_entries, mut content_text) = extract_content_entries(item);
    let encrypted = item
        .get("encrypted_content")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let id = item
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            let slot = streamed.as_ref()?;
            slot.id.clone()
        });

    if let Some(slot) = streamed {
        if summary_entries.is_empty() && !slot.summary_text.is_empty() {
            summary_entries.push(json!({ "type": "summary_text", "text": slot.summary_text }));
            summary_text = Some(slot.summary_text);
        }
        if content_entries.is_empty() && !slot.content_text.is_empty() {
            content_entries.push(json!({ "type": "reasoning_text", "text": slot.content_text }));
            content_text = Some(slot.content_text);
        }
    }

    let display_text = summary_text.or(content_text);
    if display_text.is_none() && encrypted.is_none() {
        return None;
    }

    let mut replay = Map::new();
    replay.insert("type".to_owned(), json!("reasoning"));
    replay.insert("summary".to_owned(), Value::Array(summary_entries));
    if let Some(id) = &id {
        replay.insert("id".to_owned(), json!(id));
    }
    if !content_entries.is_empty() {
        replay.insert("content".to_owned(), Value::Array(content_entries));
    }
    if let Some(encrypted) = &encrypted {
        replay.insert("encrypted_content".to_owned(), json!(encrypted));
    }

    Some(ReasoningBlock {
        format: format_name.to_owned(),
        kind: REASONING_ITEM_KIND.to_owned(),
        text: display_text,
        signature: None,
        data: Some(Value::Object(replay).to_string()),
        id,
        source_model: None,
        tool_call_ids: Vec::new(),
    })
}

pub(super) fn reasoning_block_from_streamed(
    format_name: &str,
    slot: StreamedReasoning,
) -> Option<ReasoningBlock> {
    if slot.summary_text.is_empty() && slot.content_text.is_empty() {
        return None;
    }
    let summary_entries = if slot.summary_text.is_empty() {
        Vec::new()
    } else {
        vec![json!({ "type": "summary_text", "text": slot.summary_text })]
    };
    let content_entries = if slot.content_text.is_empty() {
        Vec::new()
    } else {
        vec![json!({ "type": "reasoning_text", "text": slot.content_text })]
    };
    let display_text = if !slot.summary_text.is_empty() {
        Some(slot.summary_text)
    } else {
        Some(slot.content_text)
    };
    let mut replay = Map::new();
    replay.insert("type".to_owned(), json!("reasoning"));
    replay.insert("summary".to_owned(), Value::Array(summary_entries));
    if let Some(id) = &slot.id {
        replay.insert("id".to_owned(), json!(id));
    }
    if !content_entries.is_empty() {
        replay.insert("content".to_owned(), Value::Array(content_entries));
    }
    Some(ReasoningBlock {
        format: format_name.to_owned(),
        kind: REASONING_ITEM_KIND.to_owned(),
        text: display_text,
        signature: None,
        data: Some(Value::Object(replay).to_string()),
        id: slot.id,
        source_model: None,
        tool_call_ids: Vec::new(),
    })
}

pub(super) fn backfill_encrypted_content(existing: &mut ReasoningBlock, item: &Value) {
    let Some(encrypted) = item
        .get("encrypted_content")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    else {
        return;
    };
    if existing.kind == REASONING_ITEM_KIND
        && let Some(raw) = existing.data.as_deref()
        && let Ok(mut parsed) = serde_json::from_str::<Value>(raw)
        && let Some(object) = parsed.as_object_mut()
        && object
            .get("encrypted_content")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
    {
        object.insert("encrypted_content".to_owned(), json!(encrypted));
        existing.data = Some(parsed.to_string());
    }
}

pub(super) fn replay_reasoning_item(block: &ReasoningBlock) -> Option<Value> {
    if block.kind == REASONING_ITEM_KIND {
        let raw = block.data.as_deref()?;
        let parsed: Value = serde_json::from_str(raw).ok()?;
        return parsed.is_object().then_some(parsed);
    }
    if block.kind != LEGACY_REASONING_KIND {
        return None;
    }
    let summary = block
        .text
        .as_deref()
        .filter(|text| !text.is_empty())
        .map_or_default(|text| vec![json!({ "type": "summary_text", "text": text })]);
    let encrypted = block.data.as_deref().filter(|value| !value.is_empty());
    if encrypted.is_none() && summary.is_empty() {
        return None;
    }
    let mut item = Map::new();
    item.insert("type".to_owned(), json!("reasoning"));
    item.insert("summary".to_owned(), Value::Array(summary));
    if let Some(encrypted) = encrypted {
        item.insert("encrypted_content".to_owned(), json!(encrypted));
    }
    if let Some(id) = &block.id {
        item.insert("id".to_owned(), json!(id));
    }
    Some(Value::Object(item))
}
