use serde_json::{Map, Value};

use crate::provider::{ModelStreamEvent, ReasoningBlock, ToolCall};

pub(super) const NAME: &str = "chat-completions";
pub(super) const REASONING_TEXT: &str = "reasoning_content";
const TEXT_FIELDS: [&str; 3] = [REASONING_TEXT, "reasoning", "reasoning_text"];
const DETAILS: &str = "reasoning_details";
const OPAQUE: &str = "reasoning_opaque";

#[derive(Default)]
pub(super) struct ChatReasoning {
    text: Option<(&'static str, String)>,
    details: Vec<Value>,
    opaque: Option<String>,
}

impl ChatReasoning {
    pub(super) fn collect(
        &mut self,
        message: &Value,
        streamed: bool,
        events: &dyn Fn(ModelStreamEvent),
    ) {
        let raw = TEXT_FIELDS.into_iter().find_map(|field| {
            let text = message
                .get(field)?
                .as_str()
                .filter(|text| !text.is_empty())?;
            Some((field, text))
        });
        if let Some((field, text)) = raw {
            self.text
                .get_or_insert_with(|| (field, String::new()))
                .1
                .push_str(text);
            events(ModelStreamEvent::ThinkingDelta(text.to_owned()));
        }
        if let Some(opaque) = message
            .get(OPAQUE)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
        {
            self.opaque = Some(opaque.to_owned());
        }
        if let Some(details) = message.get(DETAILS).and_then(Value::as_array) {
            let previous_frame_tail = self.details.len().checked_sub(1);
            for (position, detail) in details.iter().enumerate() {
                if detail.get("type").and_then(Value::as_str).is_none() {
                    continue;
                }
                if self.text.is_none()
                    && let Some(text) = detail_text(detail).filter(|text| !text.is_empty())
                {
                    events(ModelStreamEvent::ThinkingDelta(text.to_owned()));
                }
                if streamed && detail_text_key(detail).is_some() {
                    let match_index = self
                        .details
                        .iter()
                        .rposition(|previous| same_detail(previous, detail))
                        .or_else(|| (position == 0).then_some(previous_frame_tail).flatten());
                    if let Some(match_index) = match_index
                        && let Some(existing) = self.details.get_mut(match_index)
                        && merge_text_detail(existing, detail)
                    {
                        continue;
                    }
                }
                self.details.push(detail.clone());
            }
        }
    }

    pub(super) fn finish(self, calls: &[ToolCall]) -> Vec<ReasoningBlock> {
        let (kind, text, data, signature) = if !self.details.is_empty() {
            let text = self.text.map(|(_, text)| text).or_else(|| {
                let text = self
                    .details
                    .iter()
                    .filter_map(detail_text)
                    .collect::<Vec<_>>()
                    .join("\n");
                (!text.is_empty()).then_some(text)
            });
            (
                DETAILS,
                text,
                Some(Value::Array(self.details).to_string()),
                None,
            )
        } else if let Some((field, text)) = self.text {
            (field, Some(text), None, self.opaque)
        } else if self.opaque.is_some() {
            (OPAQUE, None, None, self.opaque)
        } else {
            return Vec::new();
        };
        vec![ReasoningBlock {
            format: NAME.to_owned(),
            kind: kind.to_owned(),
            text,
            signature,
            data,
            id: None,
            source_model: None,
            tool_call_ids: calls.iter().map(|call| call.call_id.clone()).collect(),
        }]
    }
}

fn detail_text(detail: &Value) -> Option<&str> {
    detail.get(detail_text_key(detail)?)?.as_str()
}

fn detail_text_key(detail: &Value) -> Option<&'static str> {
    match detail.get("type")?.as_str()? {
        "reasoning.text" => Some("text"),
        "reasoning.summary" => Some("summary"),
        _ => None,
    }
}

fn same_detail(previous: &Value, incoming: &Value) -> bool {
    detail_text_key(previous) == detail_text_key(incoming)
        && ["index", "id"].into_iter().any(|key| {
            incoming
                .get(key)
                .is_some_and(|value| !value.is_null() && previous.get(key) == Some(value))
        })
}

fn merge_text_detail(previous: &mut Value, incoming: &Value) -> bool {
    let Some(key) = detail_text_key(incoming) else {
        return false;
    };
    if detail_text_key(previous) != Some(key) {
        return false;
    }
    let (Some(previous), Some(incoming)) = (previous.as_object_mut(), incoming.as_object()) else {
        return false;
    };
    if incoming.iter().any(|(name, value)| {
        name != key
            && !value.is_null()
            && previous
                .get(name)
                .is_some_and(|known| !known.is_null() && known != value)
    }) {
        return false;
    }
    if let Some(text) = incoming.get(key).and_then(Value::as_str) {
        let entry = previous.entry(key).or_insert(Value::Null);
        let mut combined = match std::mem::take(entry) {
            Value::String(text) => text,
            _ => String::new(),
        };
        combined.push_str(text);
        *entry = Value::String(combined);
    }
    for (name, value) in incoming {
        if name != key && !value.is_null() {
            let entry = previous.entry(name).or_insert(Value::Null);
            if entry.is_null() {
                *entry = value.clone();
            }
        }
    }
    true
}

pub(super) fn replay_fields(block: &ReasoningBlock) -> Option<Map<String, Value>> {
    if block.format != NAME || block.source_model.is_none() {
        return None;
    }
    let mut fields = Map::new();
    if block.kind == DETAILS {
        let details: Vec<Value> = serde_json::from_str(block.data.as_deref()?).ok()?;
        if !details.is_empty() {
            fields.insert(DETAILS.to_owned(), Value::Array(details));
        }
    } else if block.kind == OPAQUE || TEXT_FIELDS.contains(&block.kind.as_str()) {
        if let Some(text) = block.text.as_ref().filter(|_| block.kind != OPAQUE) {
            fields.insert(block.kind.clone(), Value::String(text.clone()));
        }
        if let Some(opaque) = &block.signature {
            fields.insert(OPAQUE.to_owned(), Value::String(opaque.clone()));
        }
    }
    (!fields.is_empty()).then_some(fields)
}
