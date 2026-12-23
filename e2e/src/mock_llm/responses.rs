use std::convert::Infallible;

use axum::{
    body::{Body, Bytes},
    http::{StatusCode, header},
    response::Response,
};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::sync::watch;

pub(super) fn chat_text_reply(text: String) -> Response {
    let event1 = json!({
        "choices": [{ "delta": { "content": text }, "finish_reason": Value::Null }]
    });
    let event2 = json!({
        "choices": [{ "delta": {}, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 12, "completion_tokens": 5 }
    });
    let sse = format!("data: {event1}\n\ndata: {event2}\n\ndata: [DONE]\n\n");
    text_response(StatusCode::OK, "text/event-stream", &sse)
}

pub(super) fn tool_reply(
    target: &str,
    body_json: &Value,
    call_id: String,
    name: String,
    arguments: String,
) -> Response {
    if target.ends_with("/responses") {
        responses_tool_reply(call_id, name, arguments)
    } else if body_json.get("stream").and_then(Value::as_bool) != Some(true) {
        json_response(
            StatusCode::OK,
            json!({
                "choices": [{
                    "message": {
                        "tool_calls": [{
                            "id": call_id,
                            "type": "function",
                            "function": { "name": name, "arguments": arguments }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }],
                "usage": { "prompt_tokens": 14, "completion_tokens": 7 }
            }),
        )
    } else {
        chat_tool_reply(call_id, name, arguments)
    }
}

pub(super) fn gated_stream_reply(
    first_sse: String,
    remainder_sse: String,
    release: watch::Sender<bool>,
) -> Response {
    let mut receiver = release.subscribe();
    let initial =
        futures_util::stream::iter(vec![Ok::<Bytes, Infallible>(Bytes::from(first_sse))]);
    let remainder = futures_util::stream::once(async move {
        let _ = receiver.wait_for(|released| *released).await;
        Ok::<Bytes, Infallible>(Bytes::from(remainder_sse))
    });
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream")
        .body(Body::from_stream(initial.chain(remainder)))
        .unwrap_or_else(|error| panic!("failed to build gated SSE response: {error}"))
}

pub(super) fn responses_text_reply(text: String) -> Response {
    let event1 = json!({
        "type": "response.output_text.delta",
        "delta": text
    });
    let event2 = json!({
        "type": "response.output_item.done",
        "item": {
            "type": "message",
            "content": [{ "type": "output_text", "text": text }]
        }
    });
    let event3 = json!({
        "type": "response.completed",
        "response": {
            "usage": { "input_tokens": 12, "output_tokens": 5 }
        }
    });
    let sse = format!("data: {event1}\n\ndata: {event2}\n\ndata: {event3}\n\n");
    text_response(StatusCode::OK, "text/event-stream", &sse)
}

pub(super) fn json_response(status: StatusCode, body: Value) -> Response {
    match Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
    {
        Ok(response) => response,
        Err(error) => panic!("failed to build mock JSON response: {error}"),
    }
}

pub(super) fn text_response(status: StatusCode, content_type: &str, body: &str) -> Response {
    match Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body.to_owned()))
    {
        Ok(response) => response,
        Err(error) => panic!("failed to build mock response: {error}"),
    }
}

pub(super) fn sse_chat_delta(text: &str) -> String {
    let payload = json!({
        "choices": [{
            "delta": { "content": text },
            "finish_reason": null
        }]
    });
    format!("data: {payload}\n\n")
}

pub(super) fn sse_chat_reasoning_delta(text: &str) -> String {
    let payload = json!({
        "choices": [{
            "delta": { "reasoning_content": text },
            "finish_reason": null
        }]
    });
    format!("data: {payload}\n\n")
}

pub(super) fn sse_chat_finish() -> String {
    "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":40}}\n\ndata: [DONE]\n\n".to_owned()
}

fn chat_tool_reply(call_id: String, name: String, arguments: String) -> Response {
    let event = json!({
        "choices": [{
            "delta": {
                "tool_calls": [{
                    "index": 0,
                    "id": call_id,
                    "function": {
                        "name": name,
                        "arguments": arguments,
                    }
                }]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": { "prompt_tokens": 14, "completion_tokens": 7 }
    });
    let sse = format!("data: {event}\n\ndata: [DONE]\n\n");
    text_response(StatusCode::OK, "text/event-stream", &sse)
}

fn responses_tool_reply(call_id: String, name: String, arguments: String) -> Response {
    let event1 = json!({
        "type": "response.output_item.done",
        "item": {
            "type": "function_call",
            "call_id": call_id,
            "name": name,
            "arguments": arguments
        }
    });
    let event2 = json!({
        "type": "response.completed",
        "response": {
            "usage": { "input_tokens": 14, "output_tokens": 7 }
        }
    });
    let sse = format!("data: {event1}\n\ndata: {event2}\n\n");
    text_response(StatusCode::OK, "text/event-stream", &sse)
}
