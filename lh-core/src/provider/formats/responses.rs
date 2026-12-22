use rust_i18n::t;
use std::collections::{BTreeMap, HashMap};

use serde_json::{Value, json};

use super::format::{StreamDecoder, WireFormat, join_base, selected_level};
use crate::provider::{
    FinishReason, ModelCapabilities, ModelMessage, ModelRequest, ModelResponse, ModelStreamEvent,
    ProviderError, ReasoningBlock, ResponseFormat, ThinkingStyle, ToolCall, Usage,
    http::{HttpRequest, SseEvent},
};

const REASONING_ITEM_KIND: &str = "reasoning_item";
const LEGACY_REASONING_KIND: &str = "reasoning";

pub struct Responses;

impl WireFormat for Responses {
    fn name(&self) -> &'static str {
        "responses"
    }

    fn endpoint(&self, base_url: &str) -> String {
        join_base(base_url, "responses")
    }

    fn build_request(
        &self,
        base_url: &str,
        request: &ModelRequest,
        capabilities: &ModelCapabilities,
    ) -> Result<HttpRequest, ProviderError> {
        let input: Vec<Value> = request
            .messages
            .iter()
            .flat_map(|message| item_json(message, capabilities))
            .collect();
        let mut body = json!({
            "model": request.model,
            "input": input,
            "store": false,
            "stream": true,
        });
        if !request.system.is_empty() {
            body["instructions"] = json!(request.system.join("\n\n"));
        }
        if let Some(max_output_tokens) = request.max_output_tokens {
            body["max_output_tokens"] = json!(max_output_tokens);
        }
        if let Some(temperature) = request.temperature {
            body["temperature"] = json!(temperature);
        }
        if let Some(response_format) = &request.response_format {
            body["text"] = match response_format {
                ResponseFormat::JsonObject => json!({ "format": { "type": "json_object" } }),
                ResponseFormat::JsonSchema {
                    name,
                    schema,
                    strict,
                } => json!({
                    "format": {
                        "type": "json_schema",
                        "name": name,
                        "schema": schema,
                        "strict": strict,
                    }
                }),
            };
        }
        if !request.tools.is_empty() {
            let tools: Vec<Value> = request
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "type": "function",
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.input_schema,
                    })
                })
                .collect();
            body["tools"] = Value::Array(tools);
        }
        if let Some(level) = selected_level(self.name(), request, capabilities)? {
            match capabilities.thinking_style {
                Some(ThinkingStyle::Budget) => {
                    return Err(ProviderError::invalid_request(
                        self.name(),
                        t!(crate::provider::strings::RESPONSES_NO_BUDGET).as_ref(),
                    ));
                }
                _ => {
                    body["reasoning"] = json!({
                        "effort": level,
                        "summary": "auto",
                    });
                    body["include"] = json!(["reasoning.encrypted_content"]);
                }
            }
        }
        Ok(HttpRequest::post(
            self.endpoint(base_url),
            "application/json",
            body.to_string(),
        ))
    }

    fn uses_stream(&self) -> bool {
        true
    }

    fn parse_response(&self, provider: &str, _body: &str) -> Result<ModelResponse, ProviderError> {
        Err(ProviderError::invalid_request(
            provider,
            t!(
                crate::provider::strings::FORMAT_IS_STREAMED,
                format = self.name()
            )
            .as_ref(),
        ))
    }

    fn new_stream_decoder(&self, provider: &str) -> Box<dyn StreamDecoder> {
        Box::new(ResponsesStreamDecoder {
            provider: provider.to_owned(),
            format_name: self.name(),
            text_parts: Vec::new(),
            streamed_text: String::new(),
            tool_calls: Vec::new(),
            partial_calls: Vec::new(),
            reasoning: Vec::new(),
            reasoning_slots: BTreeMap::new(),
            reasoning_item_slots: HashMap::new(),
            usage: None,
            finish_reason: None,
            next_call_index: 0,
            item_call_indices: HashMap::new(),
            output_call_indices: HashMap::new(),
        })
    }
}

#[derive(Default)]
struct PartialFunctionCall {
    call_id: String,
    tool_name: String,
    arguments: String,
}

#[derive(Default)]
struct StreamedReasoning {
    id: Option<String>,
    summary_text: String,
    content_text: String,
    needs_summary_separator: bool,
    emitted_summary: bool,
    emitted_thinking: bool,
}

struct ResponsesStreamDecoder {
    provider: String,
    format_name: &'static str,
    text_parts: Vec<String>,
    streamed_text: String,
    tool_calls: Vec<ToolCall>,
    partial_calls: Vec<PartialFunctionCall>,
    reasoning: Vec<ReasoningBlock>,
    reasoning_slots: BTreeMap<u64, StreamedReasoning>,
    reasoning_item_slots: HashMap<String, u64>,
    usage: Option<Usage>,
    finish_reason: Option<FinishReason>,
    next_call_index: usize,
    item_call_indices: HashMap<String, usize>,
    output_call_indices: HashMap<u64, usize>,
}

impl ResponsesStreamDecoder {
    fn resolve_reasoning_slot_key(&self, data: &Value) -> u64 {
        if let Some(output_index) = data.get("output_index").and_then(Value::as_u64) {
            return output_index;
        }
        if let Some(item_id) = data
            .get("item_id")
            .and_then(Value::as_str)
            .or_else(|| data.pointer("/item/id").and_then(Value::as_str))
            && let Some(&slot_key) = self.reasoning_item_slots.get(item_id)
        {
            return slot_key;
        }
        self.reasoning_slots
            .keys()
            .next_back()
            .copied()
            .unwrap_or(0)
    }

    fn reasoning_slot_mut(&mut self, data: &Value) -> &mut StreamedReasoning {
        let key = self.resolve_reasoning_slot_key(data);
        let item_id = data
            .get("item_id")
            .and_then(Value::as_str)
            .or_else(|| data.pointer("/item/id").and_then(Value::as_str))
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        if let Some(id) = &item_id {
            self.reasoning_item_slots.insert(id.clone(), key);
        }
        let slot = self.reasoning_slots.entry(key).or_default();
        if slot.id.is_none() {
            slot.id = item_id;
        }
        slot
    }

    fn take_reasoning_slot(&mut self, data: &Value, item: &Value) -> Option<StreamedReasoning> {
        let item_id = item
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| data.get("item_id").and_then(Value::as_str));
        let key = data
            .get("output_index")
            .and_then(Value::as_u64)
            .filter(|index| self.reasoning_slots.contains_key(index))
            .or_else(|| item_id.and_then(|id| self.reasoning_item_slots.get(id).copied()));
        let removed = key.and_then(|slot_key| self.reasoning_slots.remove(&slot_key));
        if let Some(id) = item_id {
            self.reasoning_item_slots.remove(id);
        }
        removed
    }

    fn resolve_call_index(&self, data: &Value) -> Option<usize> {
        data.get("item_id")
            .and_then(Value::as_str)
            .and_then(|id| self.item_call_indices.get(id).copied())
            .or_else(|| {
                data.get("output_index")
                    .and_then(Value::as_u64)
                    .and_then(|index| self.output_call_indices.get(&index).copied())
            })
            .or_else(|| self.next_call_index.checked_sub(1))
    }

    fn flush_remaining_reasoning_slots(&mut self) {
        let slots = std::mem::take(&mut self.reasoning_slots);
        self.reasoning_item_slots.clear();
        for slot in slots.into_values() {
            if let Some(block) = reasoning_block_from_streamed(self.format_name, slot) {
                self.reasoning.push(block);
            }
        }
    }

    fn backfill_from_response_output(
        &mut self,
        output: Option<&Value>,
        events: &dyn Fn(ModelStreamEvent),
    ) {
        let Some(items) = output.and_then(Value::as_array) else {
            return;
        };
        let had_reasoning = !self.reasoning.is_empty();
        let had_text = !self.text_parts.is_empty() || !self.streamed_text.is_empty();
        let had_calls = !self.tool_calls.is_empty();
        for item in items {
            match item.get("type").and_then(Value::as_str) {
                Some("reasoning") => {
                    let item_id = item
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty());
                    if let Some(id) = item_id
                        && let Some(existing) = self
                            .reasoning
                            .iter_mut()
                            .find(|block| block.id.as_deref() == Some(id))
                    {
                        backfill_encrypted_content(existing, item);
                        continue;
                    }
                    if had_reasoning && item_id.is_none() {
                        continue;
                    }
                    let slot = item_id
                        .and_then(|id| self.reasoning_item_slots.remove(id))
                        .and_then(|slot_key| self.reasoning_slots.remove(&slot_key));
                    let emitted_before = slot
                        .as_ref()
                        .is_some_and(|streamed| streamed.emitted_thinking);
                    if let Some(block) = build_reasoning_block(self.format_name, item, slot) {
                        if !emitted_before
                            && let Some(text) =
                                block.text.as_deref().filter(|text| !text.is_empty())
                        {
                            events(ModelStreamEvent::ThinkingDelta(text.to_owned()));
                        }
                        self.reasoning.push(block);
                    }
                }
                Some("message") if !had_text => {
                    for text in extract_message_texts(item) {
                        if !text.is_empty() {
                            events(ModelStreamEvent::TextDelta(text.clone()));
                            self.text_parts.push(text);
                        }
                    }
                }
                Some("function_call") if !had_calls => {
                    if let Some(call) = function_call(item) {
                        self.tool_calls.push(call);
                    }
                }
                _ => {}
            }
        }
    }
}

impl StreamDecoder for ResponsesStreamDecoder {
    fn on_event(
        &mut self,
        event: &SseEvent,
        events: &dyn Fn(ModelStreamEvent),
    ) -> Result<bool, ProviderError> {
        if event.data.trim() == "[DONE]" {
            return Ok(true);
        }
        let data: Value = serde_json::from_str(&event.data)
            .map_err(|error| ProviderError::invalid_request(&self.provider, error.to_string()))?;
        let kind = event
            .event
            .as_deref()
            .or_else(|| data.get("type").and_then(Value::as_str));
        match kind {
            Some("response.output_text.delta") | Some("response.refusal.delta") => {
                if let Some(delta) = data
                    .get("delta")
                    .and_then(Value::as_str)
                    .filter(|delta| !delta.is_empty())
                {
                    self.streamed_text.push_str(delta);
                    events(ModelStreamEvent::TextDelta(delta.to_owned()));
                }
            }
            Some("response.reasoning_summary_text.delta") => {
                if let Some(delta) = data
                    .get("delta")
                    .and_then(Value::as_str)
                    .filter(|delta| !delta.is_empty())
                {
                    let slot = self.reasoning_slot_mut(&data);
                    if slot.needs_summary_separator {
                        slot.needs_summary_separator = false;
                        slot.summary_text.push_str("\n\n");
                        events(ModelStreamEvent::ThinkingDelta("\n\n".to_owned()));
                    }
                    slot.summary_text.push_str(delta);
                    slot.emitted_summary = true;
                    slot.emitted_thinking = true;
                    events(ModelStreamEvent::ThinkingDelta(delta.to_owned()));
                }
            }
            Some("response.reasoning_summary_part.done") => {
                let slot = self.reasoning_slot_mut(&data);
                if !slot.summary_text.is_empty() {
                    slot.needs_summary_separator = true;
                }
            }
            Some("response.reasoning_text.delta") | Some("response.reasoning.delta") => {
                if let Some(delta) = data
                    .get("delta")
                    .and_then(Value::as_str)
                    .filter(|delta| !delta.is_empty())
                {
                    let slot = self.reasoning_slot_mut(&data);
                    slot.content_text.push_str(delta);
                    if !slot.emitted_summary {
                        slot.emitted_thinking = true;
                        events(ModelStreamEvent::ThinkingDelta(delta.to_owned()));
                    }
                }
            }
            Some("response.output_item.added") => {
                let item = &data["item"];
                match item.get("type").and_then(Value::as_str) {
                    Some("function_call") => {
                        let index = self.next_call_index;
                        self.next_call_index += 1;
                        if let Some(item_id) = item.get("id").and_then(Value::as_str) {
                            self.item_call_indices.insert(item_id.to_owned(), index);
                        }
                        if let Some(output_index) = data.get("output_index").and_then(Value::as_u64)
                        {
                            self.output_call_indices.insert(output_index, index);
                        }
                        let call_id = item
                            .get("call_id")
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        let tool_name = item.get("name").and_then(Value::as_str).map(str::to_owned);
                        let arguments = item
                            .get("arguments")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        self.partial_calls.push(PartialFunctionCall {
                            call_id: call_id.clone().unwrap_or_default(),
                            tool_name: tool_name.clone().unwrap_or_default(),
                            arguments: arguments.clone(),
                        });
                        events(ModelStreamEvent::ToolCallDelta {
                            index,
                            call_id,
                            tool_name,
                            arguments_delta: arguments,
                        });
                    }
                    Some("reasoning") => {
                        let _ = self.reasoning_slot_mut(&data);
                    }
                    _ => {}
                }
            }
            Some("response.function_call_arguments.delta") => {
                if let Some(delta) = data.get("delta").and_then(Value::as_str) {
                    let index = self.resolve_call_index(&data).unwrap_or(0);
                    if let Some(call) = self.partial_calls.get_mut(index) {
                        call.arguments.push_str(delta);
                    }
                    events(ModelStreamEvent::ToolCallDelta {
                        index,
                        call_id: None,
                        tool_name: None,
                        arguments_delta: delta.to_owned(),
                    });
                }
            }
            Some("response.function_call_arguments.done") => {
                if let Some(arguments) = data.get("arguments").and_then(Value::as_str)
                    && let Some(index) = self.resolve_call_index(&data)
                    && let Some(call) = self.partial_calls.get_mut(index)
                {
                    call.arguments = arguments.to_owned();
                }
            }
            Some("response.output_item.done") => {
                let item = &data["item"];
                match item.get("type").and_then(Value::as_str) {
                    Some("message") => {
                        self.text_parts.extend(extract_message_texts(item));
                    }
                    Some("function_call") => {
                        if let Some(call) = function_call(item) {
                            self.tool_calls.push(call);
                        }
                    }
                    Some("reasoning") => {
                        let slot = self.take_reasoning_slot(&data, item);
                        let emitted_before = slot
                            .as_ref()
                            .is_some_and(|streamed| streamed.emitted_thinking);
                        if let Some(block) = build_reasoning_block(self.format_name, item, slot) {
                            if !emitted_before
                                && let Some(text) =
                                    block.text.as_deref().filter(|text| !text.is_empty())
                            {
                                events(ModelStreamEvent::ThinkingDelta(text.to_owned()));
                            }
                            self.reasoning.push(block);
                        }
                    }
                    _ => {}
                }
            }
            Some("response.completed") => {
                self.backfill_from_response_output(data.pointer("/response/output"), events);
                self.flush_remaining_reasoning_slots();
                self.usage = data.pointer("/response/usage").map(parse_usage);
                if let Some(usage) = self.usage {
                    events(ModelStreamEvent::Usage(usage));
                }
                self.finish_reason = Some(if self.tool_calls.is_empty() {
                    FinishReason::Stop
                } else {
                    FinishReason::ToolCalls
                });
                return Ok(true);
            }
            Some("response.incomplete") => {
                self.backfill_from_response_output(data.pointer("/response/output"), events);
                self.flush_remaining_reasoning_slots();
                self.usage = data.pointer("/response/usage").map(parse_usage);
                if let Some(usage) = self.usage {
                    events(ModelStreamEvent::Usage(usage));
                }
                self.finish_reason = Some(
                    match data
                        .pointer("/response/incomplete_details/reason")
                        .and_then(Value::as_str)
                    {
                        Some("max_output_tokens") => FinishReason::Length,
                        Some("content_filter") => FinishReason::ContentFilter,
                        Some(other) => FinishReason::Other(other.to_owned()),
                        None => FinishReason::Length,
                    },
                );
                return Ok(true);
            }
            Some("response.failed") => {
                let detail = data
                    .pointer("/response/error/message")
                    .and_then(Value::as_str)
                    .map_or_else(
                        || t!(crate::provider::strings::RESPONSE_FAILED).to_string(),
                        str::to_owned,
                    );
                return Err(ProviderError::outage(&self.provider, detail));
            }
            Some("error") => {
                let detail = data
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .or_else(|| data.get("message").and_then(Value::as_str))
                    .or_else(|| data.get("error").and_then(Value::as_str))
                    .map_or_else(
                        || t!(crate::provider::strings::STREAM_ERROR).to_string(),
                        str::to_owned,
                    );
                return Err(ProviderError::outage(&self.provider, detail));
            }
            _ => {}
        }
        Ok(false)
    }

    fn finish(mut self: Box<Self>) -> Result<ModelResponse, ProviderError> {
        self.flush_remaining_reasoning_slots();
        let text = if !self.text_parts.is_empty() {
            Some(self.text_parts.concat())
        } else if !self.streamed_text.is_empty() {
            Some(self.streamed_text)
        } else {
            None
        };
        let tool_calls = if !self.tool_calls.is_empty() {
            self.tool_calls
        } else {
            self.partial_calls
                .into_iter()
                .filter(|call| !call.call_id.is_empty() && !call.tool_name.is_empty())
                .map(|call| ToolCall {
                    call_id: call.call_id,
                    tool_name: call.tool_name,
                    arguments: call.arguments,
                })
                .collect()
        };
        Ok(ModelResponse {
            text,
            tool_calls,
            usage: self.usage,
            finish_reason: self.finish_reason,
            reasoning: self.reasoning,
            protocol: None,
            thinking_level: None,
        })
    }
}

fn extract_message_texts(item: &Value) -> Vec<String> {
    item.get("content")
        .and_then(Value::as_array)
        .map(|content| {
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
        .unwrap_or_default()
}

fn extract_summary_entries(item: &Value) -> (Vec<Value>, Option<String>) {
    let entries: Vec<Value> = item
        .get("summary")
        .and_then(Value::as_array)
        .map(|items| {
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
        })
        .unwrap_or_default();
    let joined = entries
        .iter()
        .filter_map(|entry| entry.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n\n");
    let text = (!joined.is_empty()).then_some(joined);
    (entries, text)
}

fn extract_content_entries(item: &Value) -> (Vec<Value>, Option<String>) {
    let entries: Vec<Value> = item
        .get("content")
        .and_then(Value::as_array)
        .map(|items| {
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
        })
        .unwrap_or_default();
    let joined = entries
        .iter()
        .filter_map(|entry| entry.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n\n");
    let text = (!joined.is_empty()).then_some(joined);
    (entries, text)
}

fn build_reasoning_block(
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
        .or_else(|| streamed.as_ref().and_then(|slot| slot.id.clone()));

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

    let mut replay = json!({
        "type": "reasoning",
        "summary": summary_entries,
    });
    if let Some(id) = &id {
        replay["id"] = json!(id);
    }
    if !content_entries.is_empty() {
        replay["content"] = Value::Array(content_entries);
    }
    if let Some(encrypted) = &encrypted {
        replay["encrypted_content"] = json!(encrypted);
    }

    Some(ReasoningBlock {
        format: format_name.to_owned(),
        kind: REASONING_ITEM_KIND.to_owned(),
        text: display_text,
        signature: None,
        data: Some(replay.to_string()),
        id,
        source_model: None,
        tool_call_ids: Vec::new(),
    })
}

fn reasoning_block_from_streamed(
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
    let mut replay = json!({
        "type": "reasoning",
        "summary": summary_entries,
    });
    if let Some(id) = &slot.id {
        replay["id"] = json!(id);
    }
    if !content_entries.is_empty() {
        replay["content"] = Value::Array(content_entries);
    }
    Some(ReasoningBlock {
        format: format_name.to_owned(),
        kind: REASONING_ITEM_KIND.to_owned(),
        text: display_text,
        signature: None,
        data: Some(replay.to_string()),
        id: slot.id,
        source_model: None,
        tool_call_ids: Vec::new(),
    })
}

fn backfill_encrypted_content(existing: &mut ReasoningBlock, item: &Value) {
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

fn item_json(message: &ModelMessage, capabilities: &ModelCapabilities) -> Vec<Value> {
    match message {
        ModelMessage::User { text } => {
            vec![
                json!({ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": text }] }),
            ]
        }
        ModelMessage::Assistant { text } => {
            vec![
                json!({ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": text }] }),
            ]
        }
        ModelMessage::AssistantReasoning { blocks } => blocks
            .iter()
            .filter(|block| block.format == "responses")
            .filter_map(replay_reasoning_item)
            .collect(),
        ModelMessage::AssistantToolCall { call } => vec![json!({
            "type": "function_call",
            "call_id": call.call_id,
            "name": call.tool_name,
            "arguments": call.replay_arguments(),
        })],
        ModelMessage::ToolResult {
            call_id,
            text,
            images,
        } => {
            if images.is_empty() {
                return vec![
                    json!({ "type": "function_call_output", "call_id": call_id, "output": text }),
                ];
            }
            if !super::format::vision_enabled(capabilities) {
                let noted = format!("{text}\n\n{}", super::format::image_note());
                return vec![
                    json!({ "type": "function_call_output", "call_id": call_id, "output": noted }),
                ];
            }
            let mut content = vec![
                json!({ "type": "input_text", "text": t!(crate::provider::strings::IMAGE_FROM_TOOL_RESULT, call_id = call_id.as_str()).to_string() }),
            ];
            for image in images {
                content.push(
                    json!({ "type": "input_image", "image_url": super::format::data_url(image) }),
                );
            }
            vec![
                json!({ "type": "function_call_output", "call_id": call_id, "output": text }),
                json!({ "type": "message", "role": "user", "content": content }),
            ]
        }
    }
}

fn replay_reasoning_item(block: &ReasoningBlock) -> Option<Value> {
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
        .map(|text| vec![json!({ "type": "summary_text", "text": text })])
        .unwrap_or_default();
    let encrypted = block.data.as_deref().filter(|value| !value.is_empty());
    if encrypted.is_none() && summary.is_empty() {
        return None;
    }
    let mut item = json!({
        "type": "reasoning",
        "summary": summary,
    });
    if let Some(encrypted) = encrypted {
        item["encrypted_content"] = json!(encrypted);
    }
    if let Some(id) = &block.id {
        item["id"] = json!(id);
    }
    Some(item)
}

fn function_call(item: &Value) -> Option<ToolCall> {
    Some(ToolCall {
        call_id: item.get("call_id")?.as_str()?.to_owned(),
        tool_name: item.get("name")?.as_str()?.to_owned(),
        arguments: item
            .get("arguments")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    })
}

fn parse_usage(usage: &Value) -> Usage {
    let input = usage
        .get("input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output = usage
        .get("output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_read = usage
        .pointer("/input_tokens_details/cached_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_write = usage
        .pointer("/input_tokens_details/cache_write_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let reasoning = usage
        .pointer("/output_tokens_details/reasoning_tokens")
        .and_then(Value::as_u64);
    Usage {
        uncached_input: input.saturating_sub(cache_read + cache_write),
        cache_read,
        cache_write,
        output,
        reasoning,
    }
}
