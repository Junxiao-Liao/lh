use std::{sync::atomic::AtomicBool, time::Duration};

use serde_json::{Value as Json, json};
use tokio_util::sync::CancellationToken;

use super::{
    error::McpError,
    types::{McpToolCallResult, McpToolDescriptor, ToolList},
};

pub(super) const PROTOCOL_VERSION: &str = "2025-03-26";
const INITIALIZE: &str = "initialize";
const METHOD_NOT_FOUND: i64 = -32601;
pub(super) const MAX_MESSAGE_BYTES: usize = 256 * 1024 * 1024;
const LONGEST_ENVELOPE: usize = 256;
const MOST_CURSORS_FOLLOWED: usize = 1000;

#[async_trait::async_trait]
pub(super) trait McpTransport: Send + Sync {
    async fn request(
        &self,
        method: &str,
        params: Json,
        timeout: Option<Duration>,
        cancel: &CancellationToken,
    ) -> Result<Json, McpError>;

    async fn notify(&self, method: &str, params: Json) -> Result<(), McpError>;

    fn is_alive(&self) -> bool;

    fn tools_changed(&self) -> &AtomicBool;

    async fn close(&self);
}

pub(super) async fn initialize_session(
    transport: &dyn McpTransport,
    timeout: Option<Duration>,
    cancel: &CancellationToken,
) -> Result<(), McpError> {
    let params = json!({
        "protocolVersion": PROTOCOL_VERSION,
        "capabilities": {},
        "clientInfo": {
            "name": "lh",
            "version": env!("CARGO_PKG_VERSION"),
        }
    });
    let _ = transport
        .request(INITIALIZE, params, timeout, cancel)
        .await?;
    let _ = transport
        .notify("notifications/initialized", json!({}))
        .await;
    Ok(())
}

pub(super) async fn list_all_tools(
    server_name: &str,
    transport: &dyn McpTransport,
    timeout: Option<Duration>,
    cancel: &CancellationToken,
) -> Result<ToolList, McpError> {
    let mut list = ToolList::default();
    let mut cursors: Vec<String> = Vec::new();
    loop {
        let params = match cursors.last() {
            Some(cursor) => json!({ "cursor": cursor }),
            None => json!({}),
        };
        let page = transport
            .request("tools/list", params, timeout, cancel)
            .await?;
        list.tools.extend(tools_of_page(server_name, &page));
        let next = page
            .get("nextCursor")
            .and_then(Json::as_str)
            .filter(|cursor| !cursor.is_empty())
            .map(str::to_owned);
        let Some(next) = next else { break };
        if cursors.contains(&next) || cursors.len() == MOST_CURSORS_FOLLOWED {
            list.has_no_end = true;
            break;
        }
        cursors.push(next);
    }
    list.tools.sort_by(|left, right| left.tool.cmp(&right.tool));
    list.tools.dedup_by(|later, first| later.tool == first.tool);
    Ok(list)
}

fn tools_of_page<'a>(
    server_name: &'a str,
    page: &'a Json,
) -> impl Iterator<Item = McpToolDescriptor> + 'a {
    let items = page.get("tools").and_then(Json::as_array);
    items.into_iter().flatten().filter_map(move |item| {
        let name = item.get("name").and_then(Json::as_str)?;
        let description = item.get("description").and_then(Json::as_str);
        let read_only_hint = item
            .get("annotations")
            .and_then(|annotations| annotations.get("readOnlyHint"))
            .and_then(Json::as_bool);
        Some(McpToolDescriptor::from_raw(
            server_name,
            name.to_owned(),
            description.unwrap_or_default().to_owned(),
            item.get("inputSchema")
                .cloned()
                .unwrap_or_else(|| json!({ "type": "object" })),
            read_only_hint.unwrap_or(false),
        ))
    })
}

pub(super) fn says_that_tools_changed(message: &Json) -> bool {
    message.get("method").and_then(Json::as_str) == Some("notifications/tools/list_changed")
}

pub(super) async fn call_remote_tool(
    transport: &dyn McpTransport,
    tool_name: &str,
    arguments: Json,
    cancel: &CancellationToken,
) -> Result<McpToolCallResult, McpError> {
    let params = json!({
        "name": tool_name,
        "arguments": arguments,
    });
    let result = transport
        .request("tools/call", params, None, cancel)
        .await?;
    let is_error = result
        .get("isError")
        .and_then(Json::as_bool)
        .unwrap_or(false);
    let text = extract_call_text(&result);
    Ok(McpToolCallResult {
        content: result,
        text,
        is_error,
    })
}

pub(super) fn extract_call_text(result: &Json) -> String {
    if let Some(items) = result.get("content").and_then(Json::as_array) {
        let mut parts = Vec::new();
        for item in items {
            let kind = item.get("type").and_then(Json::as_str).unwrap_or("text");
            if kind == "text"
                && let Some(text) = item.get("text").and_then(Json::as_str)
            {
                parts.push(text.to_owned());
            } else {
                parts.push(item.to_string());
            }
        }
        if !parts.is_empty() {
            return parts.join("\n");
        }
    }
    if let Some(structured) = result.get("structuredContent") {
        return structured.to_string();
    }
    result.to_string()
}

pub(super) fn validate_tool_arguments(
    server: &str,
    tool: &str,
    schema: &Json,
    arguments: &Json,
) -> Result<(), McpError> {
    let Ok(validator) = jsonschema::validator_for(schema) else {
        return Ok(());
    };
    let errors: Vec<String> = validator
        .iter_errors(arguments)
        .map(|error| error.to_string())
        .collect();
    if errors.is_empty() {
        return Ok(());
    }
    let schema_text = serde_json::to_string(schema).unwrap_or_else(|_| "{}".to_owned());
    Err(McpError::SchemaMismatch {
        server: server.to_owned(),
        tool: tool.to_owned(),
        error: errors.join("; "),
        schema: schema_text,
    })
}

pub(super) fn answered_request_of_a_cut_message(start: &[u8]) -> Option<u64> {
    let start = String::from_utf8_lossy(start.get(..LONGEST_ENVELOPE)?).into_owned();
    let envelope = start.split_once("\"result\"")?.0;
    let id: String = envelope
        .split_once("\"id\"")?
        .1
        .trim_start_matches([' ', ':'])
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    id.parse().ok()
}

pub(super) fn answered_request(message: &Json) -> Option<u64> {
    let is_answer = message.get("method").is_none();
    is_answer
        .then(|| message.get("id").and_then(Json::as_u64))
        .flatten()
}

pub(super) fn cancelled_notification(method: &str, request_id: u64) -> Option<Json> {
    (method != INITIALIZE).then(|| {
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/cancelled",
            "params": { "requestId": request_id },
        })
    })
}

pub(super) fn answer_for_server(message: &Json) -> Option<Json> {
    let id = message.get("id").filter(|id| !id.is_null())?;
    let method = message.get("method").and_then(Json::as_str)?;
    Some(if method == "ping" {
        json!({ "jsonrpc": "2.0", "id": id, "result": {} })
    } else {
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": METHOD_NOT_FOUND, "message": "Method not found" }
        })
    })
}

pub(super) fn extract_jsonrpc_result(server_name: &str, message: &Json) -> Result<Json, McpError> {
    if let Some(error) = message.get("error") {
        let detail = error
            .get("message")
            .and_then(Json::as_str)
            .map_or_else(|| error.to_string(), str::to_owned);
        return Err(McpError::Protocol {
            name: server_name.to_owned(),
            detail,
        });
    }
    message
        .get("result")
        .cloned()
        .ok_or_else(|| McpError::MissingResult {
            name: server_name.to_owned(),
        })
}
