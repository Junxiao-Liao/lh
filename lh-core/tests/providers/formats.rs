//! Each wire format serves a turn against a local stub: tool calls and call-ID
//! linkage round-trip, usage is normalized without double-counting, and
//! 401/quota/outage/network stay distinguishable.

use std::sync::{Arc, Mutex};

use lh_core::testing::provider::{
    ImagePart, ModelCapabilities, ModelMessage, ModelRequest, ProviderErrorKind, ToolCall,
    ToolDefinition,
    formats::{ChatCompletions, Messages, Responses, WireFormat},
    http::{HttpClient, HttpRequest, RetryPolicy, execute},
};

use super::stub::{StubResponse, StubServer};

fn request() -> ModelRequest {
    ModelRequest {
        model: "test-model".to_owned(),
        system: Vec::new(),
        messages: vec![
            ModelMessage::User {
                text: "list files".to_owned(),
            },
            ModelMessage::AssistantToolCall {
                call: ToolCall {
                    call_id: "call_1".to_owned(),
                    tool_name: "bash".to_owned(),
                    arguments: "{\"command\":\"ls\"}".to_owned(),
                },
            },
            ModelMessage::ToolResult {
                call_id: "call_1".to_owned(),
                text: "file.txt".to_owned(),
                images: Vec::new(),
            },
        ],
        tools: vec![ToolDefinition {
            name: "bash".to_owned(),
            description: "run a command".to_owned(),
            input_schema: serde_json::json!({"type":"object"}),
        }],
        thinking: 0.0,
        ..ModelRequest::default()
    }
}

fn run(
    format: &dyn WireFormat,
    response: StubResponse,
) -> (lh_core::testing::provider::ModelResponse, String) {
    let captured = Arc::new(Mutex::new(String::new()));
    let sink = Arc::clone(&captured);
    let server = StubServer::start(move |request| {
        *sink.lock().unwrap() = request.body.clone();
        StubResponse {
            status: response.status,
            content_type: response.content_type.clone(),
            headers: response.headers.clone(),
            body: response.body.clone(),
        }
    });
    let http_request = format
        .build_request(&server.base_url(), &request(), &Default::default())
        .unwrap()
        .with_header("authorization", "Bearer test");
    let result = execute(
        &HttpClient::new(),
        format,
        "test",
        &http_request,
        RetryPolicy {
            max_attempts: 1,
            ..Default::default()
        },
    )
    .unwrap();
    let body = captured.lock().unwrap().clone();
    (result, body)
}

#[test]
fn chat_completions_round_trips_tool_calls_and_usage() {
    let body = r#"{"choices":[{"message":{"content":"hello","tool_calls":[{"id":"call_2","type":"function","function":{"name":"bash","arguments":"{\"command\":\"pwd\"}"}}]}}],"usage":{"prompt_tokens":100,"completion_tokens":20,"prompt_tokens_details":{"cached_tokens":30,"cache_write_tokens":10},"completion_tokens_details":{"reasoning_tokens":5}}}"#;
    let (response, sent) = run(&ChatCompletions, StubResponse::json(body));
    assert_eq!(response.text.as_deref(), Some("hello"));
    assert_eq!(response.tool_calls.len(), 1);
    assert_eq!(response.tool_calls[0].call_id, "call_2");
    assert_eq!(response.tool_calls[0].tool_name, "bash");
    let usage = response.usage.unwrap();
    assert_eq!(usage.uncached_input, 60);
    assert_eq!(usage.cache_read, 30);
    assert_eq!(usage.cache_write, 10);
    assert_eq!(usage.output, 20);
    assert_eq!(usage.reasoning, Some(5));
    assert!(sent.contains("\"tool_choice\""));
    assert!(sent.contains("\"parameters\""));
}

#[test]
fn responses_round_trips_tool_calls_and_usage() {
    let body = "event: response.output_item.done\n\
data: {\"item\":{\"type\":\"message\",\"content\":[{\"type\":\"output_text\",\"text\":\"hi\"}]}}\n\n\
event: response.output_item.done\n\
data: {\"item\":{\"type\":\"function_call\",\"call_id\":\"call_3\",\"name\":\"bash\",\"arguments\":\"{}\"}}\n\n\
event: response.completed\n\
data: {\"response\":{\"usage\":{\"input_tokens\":80,\"input_tokens_details\":{\"cached_tokens\":20,\"cache_write_tokens\":5},\"output_tokens\":15,\"output_tokens_details\":{\"reasoning_tokens\":4}}}}\n\n";
    let (response, sent) = run(&Responses, StubResponse::sse(body));
    assert_eq!(response.text.as_deref(), Some("hi"));
    assert_eq!(response.tool_calls[0].call_id, "call_3");
    let usage = response.usage.unwrap();
    assert_eq!(usage.uncached_input, 55);
    assert_eq!(usage.cache_read, 20);
    assert_eq!(usage.output, 15);
    assert!(sent.contains("\"store\":false"));
    assert!(sent.contains("\"stream\":true"));
    assert!(sent.contains("function_call_output"));
}

#[test]
fn messages_round_trips_tool_calls_and_usage() {
    let body = "event: message_start\n\
data: {\"message\":{\"usage\":{\"input_tokens\":40,\"cache_read_input_tokens\":10,\"cache_creation_input_tokens\":5}}}\n\n\
event: content_block_start\n\
data: {\"index\":0,\"content_block\":{\"type\":\"text\"}}\n\n\
event: content_block_delta\n\
data: {\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hey\"}}\n\n\
event: content_block_stop\n\
data: {\"index\":0}\n\n\
event: content_block_start\n\
data: {\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"call_4\",\"name\":\"bash\"}}\n\n\
event: content_block_delta\n\
data: {\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{}\"}}\n\n\
event: content_block_stop\n\
data: {\"index\":1}\n\n\
event: message_delta\n\
data: {\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":12}}\n\n\
event: message_stop\n\
data: {}\n\n";
    let (response, sent) = run(&Messages, StubResponse::sse(body));
    assert_eq!(response.text.as_deref(), Some("hey"));
    assert_eq!(response.tool_calls[0].call_id, "call_4");
    let usage = response.usage.unwrap();
    assert_eq!(usage.uncached_input, 40);
    assert_eq!(usage.cache_read, 10);
    assert_eq!(usage.cache_write, 5);
    assert_eq!(usage.output, 12);
    assert!(sent.contains("\"input_schema\""));
    assert!(sent.contains("tool_result"));
}

#[test]
fn system_sections_map_to_each_wire_shape() {
    let mut with_sections = request();
    with_sections.system = vec!["guidance".to_owned(), "plan section".to_owned()];
    let body = |format: &dyn WireFormat, request: &ModelRequest| -> serde_json::Value {
        let http_request = format
            .build_request("http://localhost", request, &Default::default())
            .unwrap();
        serde_json::from_str(http_request.body.as_deref().unwrap()).unwrap()
    };
    let chat = body(&ChatCompletions, &with_sections);
    assert_eq!(chat["messages"][0]["role"], "system");
    assert_eq!(chat["messages"][0]["content"], "guidance");
    assert_eq!(chat["messages"][1]["content"], "plan section");
    assert_eq!(chat["messages"][2]["role"], "user");
    let messages = body(&Messages, &with_sections);
    assert_eq!(messages["system"], "guidance\n\nplan section");
    assert_eq!(messages["messages"][0]["role"], "user");
    let responses = body(&Responses, &with_sections);
    assert_eq!(responses["instructions"], "guidance\n\nplan section");
    assert_eq!(responses["input"][0]["role"], "user");
    let empty = request();
    assert!(body(&ChatCompletions, &empty)["messages"][0]["role"] == "user");
    assert!(body(&Messages, &empty).get("system").is_none());
    assert!(body(&Responses, &empty).get("instructions").is_none());
}

#[test]
fn error_classes_stay_distinguishable() {
    for (status, expected) in [
        (401, ProviderErrorKind::Authentication),
        (429, ProviderErrorKind::Quota),
        (503, ProviderErrorKind::Outage),
        (400, ProviderErrorKind::InvalidRequest),
    ] {
        let server = StubServer::start(move |_| {
            StubResponse::status(status, "{\"error\":{\"message\":\"nope\"}}")
        });
        let http_request = ChatCompletions
            .build_request(&server.base_url(), &request(), &Default::default())
            .unwrap();
        let error = execute(
            &HttpClient::new(),
            &ChatCompletions,
            "test",
            &http_request,
            RetryPolicy {
                max_attempts: 1,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(error.kind, expected, "status {status}");
        assert!(!error.to_string().contains("Bearer"));
    }
}

#[test]
fn a_network_failure_is_distinguishable() {
    let http_request = HttpRequest::get("http://127.0.0.1:1/unreachable");
    let error = execute(
        &HttpClient::new(),
        &ChatCompletions,
        "test",
        &http_request,
        RetryPolicy {
            max_attempts: 1,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(error.kind, ProviderErrorKind::Network);
}

fn image_request() -> ModelRequest {
    ModelRequest {
        model: "test-model".to_owned(),
        messages: vec![
            ModelMessage::AssistantToolCall {
                call: ToolCall {
                    call_id: "call_1".to_owned(),
                    tool_name: "read".to_owned(),
                    arguments: "{}".to_owned(),
                },
            },
            ModelMessage::ToolResult {
                call_id: "call_1".to_owned(),
                text: "pixel.png: image/png 1x1".to_owned(),
                images: vec![ImagePart {
                    mime: "image/png".to_owned(),
                    bytes: vec![1, 2, 3],
                }],
            },
        ],
        ..Default::default()
    }
}

fn body_of(format: &dyn WireFormat, capabilities: &ModelCapabilities) -> serde_json::Value {
    let request = format
        .build_request("https://example.test", &image_request(), capabilities)
        .unwrap();
    serde_json::from_str(request.body.as_deref().unwrap()).unwrap()
}

#[test]
fn image_parts_render_per_format_and_downgrade_without_vision() {
    let vision = ModelCapabilities {
        input_image: Some(true),
        ..Default::default()
    };
    let text_only = ModelCapabilities::default();

    let body = body_of(&ChatCompletions, &vision);
    let content = &body["messages"][1]["content"];
    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[1]["type"], "image_url");
    assert!(
        content[1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    let downgraded = body_of(&ChatCompletions, &text_only);
    let content = downgraded["messages"][1]["content"].as_str().unwrap();
    assert!(content.contains("[Image omitted"));

    let body = body_of(&Messages, &vision);
    let result_block = &body["messages"][1]["content"][0];
    assert_eq!(result_block["type"], "tool_result");
    assert_eq!(result_block["content"][1]["type"], "image");
    assert_eq!(
        result_block["content"][1]["source"]["media_type"],
        "image/png"
    );
    let downgraded = body_of(&Messages, &text_only);
    let content = downgraded["messages"][1]["content"][0]["content"]
        .as_str()
        .unwrap();
    assert!(content.contains("[Image omitted"));

    let body = body_of(&Responses, &vision);
    let input = body["input"].as_array().unwrap();
    assert_eq!(input[1]["type"], "function_call_output");
    assert_eq!(input[2]["type"], "message");
    assert_eq!(input[2]["content"][1]["type"], "input_image");
    let downgraded = body_of(&Responses, &text_only);
    let input = downgraded["input"].as_array().unwrap();
    assert_eq!(input.len(), 2);
    assert!(
        input[1]["output"]
            .as_str()
            .unwrap()
            .contains("[Image omitted")
    );
}

fn run_stream(
    format: &dyn WireFormat,
    response: StubResponse,
    cancel_after_first_delta: bool,
) -> (
    Result<lh_core::testing::provider::ModelResponse, lh_core::testing::provider::ProviderError>,
    Vec<lh_core::testing::provider::ModelStreamEvent>,
    String,
) {
    use std::sync::atomic::{AtomicBool, Ordering};
    let captured = Arc::new(Mutex::new(String::new()));
    let sink = Arc::clone(&captured);
    let server = StubServer::start(move |request| {
        *sink.lock().unwrap() = request.body.clone();
        StubResponse {
            status: response.status,
            content_type: response.content_type.clone(),
            headers: response.headers.clone(),
            body: response.body.clone(),
        }
    });
    let http_request = format
        .build_stream_request(&server.base_url(), &request(), &Default::default())
        .unwrap()
        .with_header("authorization", "Bearer test");
    let events = Arc::new(Mutex::new(Vec::new()));
    let collect = Arc::clone(&events);
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_flag = Arc::clone(&cancel);
    let result = lh_core::testing::provider::http::execute_stream(
        &HttpClient::new(),
        format,
        "test",
        &http_request,
        RetryPolicy {
            max_attempts: 1,
            ..Default::default()
        },
        &|event| {
            if cancel_after_first_delta
                && matches!(event, lh_core::testing::provider::ModelStreamEvent::TextDelta(_))
            {
                cancel_flag.store(true, Ordering::Relaxed);
            }
            collect.lock().unwrap().push(event);
        },
        &cancel,
    );
    let events = events.lock().unwrap().clone();
    let body = captured.lock().unwrap().clone();
    (result, events, body)
}

#[test]
fn chat_completions_streams_deltas_tool_fragments_and_usage() {
    let body = r#"data: {"choices":[{"delta":{"content":"Hel"}}]}

data: {"choices":[{"delta":{"content":"lo"}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_9","function":{"name":"bash","arguments":"{\"command\":"}}]}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"ls\"}"}}]}}]}

data: {"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":4,"prompt_tokens_details":{"cached_tokens":3}}}

data: [DONE]

"#;
    let (result, events, sent) = run_stream(&ChatCompletions, StubResponse::sse(body), false);
    let response = result.unwrap();
    assert_eq!(response.text.as_deref(), Some("Hello"));
    assert_eq!(response.tool_calls.len(), 1);
    assert_eq!(response.tool_calls[0].call_id, "call_9");
    assert_eq!(response.tool_calls[0].arguments, "{\"command\":\"ls\"}");
    let usage = response.usage.unwrap();
    assert_eq!(usage.uncached_input, 7);
    assert_eq!(usage.cache_read, 3);
    assert_eq!(usage.output, 4);
    assert!(sent.contains("\"stream\":true"));
    assert!(sent.contains("\"include_usage\":true"));
    let deltas: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            lh_core::testing::provider::ModelStreamEvent::TextDelta(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, vec!["Hel", "lo"]);
    assert!(events.iter().any(|event| matches!(
        event,
        lh_core::testing::provider::ModelStreamEvent::Usage(usage) if usage.output == 4
    )));
}

#[test]
fn messages_streams_deltas_and_cumulative_usage() {
    let body = "event: message_start\n\
data: {\"message\":{\"usage\":{\"input_tokens\":40,\"cache_read_input_tokens\":10}}}\n\n\
event: content_block_start\n\
data: {\"index\":0,\"content_block\":{\"type\":\"text\"}}\n\n\
event: content_block_delta\n\
data: {\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hey\"}}\n\n\
event: message_delta\n\
data: {\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":12}}\n\n\
event: message_stop\n\
data: {}\n\n";
    let (result, events, _) = run_stream(&Messages, StubResponse::sse(body), false);
    let response = result.unwrap();
    assert_eq!(response.text.as_deref(), Some("hey"));
    let usage = response.usage.unwrap();
    assert_eq!(usage.output, 12);
    assert!(matches!(
        &events[0],
        lh_core::testing::provider::ModelStreamEvent::Usage(usage) if usage.uncached_input == 40 && usage.output == 0
    ));
    assert!(events.iter().any(|event| matches!(
        event,
        lh_core::testing::provider::ModelStreamEvent::TextDelta(text) if text == "hey"
    )));
    assert!(matches!(
        events.last().unwrap(),
        lh_core::testing::provider::ModelStreamEvent::Usage(usage) if usage.output == 12
    ));
}

#[test]
fn responses_streams_text_deltas() {
    let body = "event: response.output_text.delta\n\
data: {\"delta\":\"hi \"}\n\n\
event: response.output_text.delta\n\
data: {\"delta\":\"there\"}\n\n\
event: response.output_item.done\n\
data: {\"item\":{\"type\":\"message\",\"content\":[{\"type\":\"output_text\",\"text\":\"hi there\"}]}}\n\n\
event: response.completed\n\
data: {\"response\":{\"usage\":{\"input_tokens\":8,\"output_tokens\":3}}}\n\n";
    let (result, events, _) = run_stream(&Responses, StubResponse::sse(body), false);
    let response = result.unwrap();
    assert_eq!(response.text.as_deref(), Some("hi there"));
    let deltas: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            lh_core::testing::provider::ModelStreamEvent::TextDelta(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, vec!["hi ", "there"]);
}

#[test]
fn cancel_between_events_stops_the_stream() {
    let body = "event: message_start\n\
data: {\"message\":{\"usage\":{\"input_tokens\":40}}}\n\n\
event: content_block_start\n\
data: {\"index\":0,\"content_block\":{\"type\":\"text\"}}\n\n\
event: content_block_delta\n\
data: {\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"first\"}}\n\n\
event: content_block_delta\n\
data: {\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"second\"}}\n\n\
event: message_stop\n\
data: {}\n\n";
    let (result, events, _) = run_stream(&Messages, StubResponse::sse(body), true);
    let error = result.unwrap_err();
    assert_eq!(error.kind, ProviderErrorKind::Cancelled);
    let deltas: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            lh_core::testing::provider::ModelStreamEvent::TextDelta(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, vec!["first"]);
}
