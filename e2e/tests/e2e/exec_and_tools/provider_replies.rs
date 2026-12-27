use std::{
    io::{Read, Write},
    net::TcpListener,
    process::Output,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use lh_e2e::fixtures::{MockWebBackendServer, TestFixture, WebReply, WebRequest};
use serde_json::{Value, json};

use super::install_auth_provider;

fn answer(text: &str) -> WebReply {
    WebReply::json(
        200,
        &json!({ "choices": [{ "message": { "content": text }, "finish_reason": "stop" }] }),
    )
}

fn event_stream(events: &[Value]) -> WebReply {
    let body: String = events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap()
            )
        })
        .collect();
    WebReply::raw_json(200, body).with_header("content-type", "text/event-stream")
}

fn message_with(block: &Value, delta: &Value, stop_reason: &str) -> WebReply {
    event_stream(&[
        json!({ "type": "message_start", "message": { "usage": { "input_tokens": 1 } } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": block }),
        json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": stop_reason }, "usage": { "output_tokens": 1 } }),
        json!({ "type": "message_stop" }),
    ])
}

fn asked_output_tokens(request: &WebRequest) -> u64 {
    request.json()["max_tokens"].as_u64().unwrap()
}

fn failure_shown_for(tag: &str, refused: WebReply) -> String {
    let fixture = TestFixture::new(tag);
    let server = MockWebBackendServer::start(move |_| refused.clone());
    fixture.configured_mock_server(&server.base_url());
    let output = fixture.run_exec_raw(&["question"], None, &[]);
    assert!(!output.status.success(), "{output:?}");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn final_text(output: &Output) -> Value {
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["final_text"].clone()
}

#[test]
fn a_model_with_an_unknown_output_limit_gets_room_and_keeps_the_limit_it_names() {
    let fixture = TestFixture::new("output-limit");
    fixture.suppress_official_extensions();
    let server = MockWebBackendServer::start(|request| {
        let asked = asked_output_tokens(request);
        if asked > 8192 {
            return WebReply::json(
                400,
                &json!({ "error": { "message": format!("max_tokens: {asked} > 8192, which is the maximum allowed number of output tokens for m3") } }),
            );
        }
        if request.body.contains("tool_result") {
            return message_with(
                &json!({ "type": "text", "text": "" }),
                &json!({ "type": "text_delta", "text": "WITHIN_LIMIT" }),
                "end_turn",
            );
        }
        message_with(
            &json!({ "type": "tool_use", "id": "look", "name": "read", "input": {} }),
            &json!({ "type": "input_json_delta", "partial_json": "{\"path\":\"AGENTS.md\"}" }),
            "tool_use",
        )
    });
    install_auth_provider(
        &fixture,
        &server.base_url(),
        "[provider.auth]\nkind = \"none\"",
        "messages",
    );
    fixture.configure_model_blocking("mock/m3");
    let output = fixture.run_exec(&["--json", "question"]);
    assert_eq!(final_text(&output), "WITHIN_LIMIT");
    let asked: Vec<u64> = server.requests().iter().map(asked_output_tokens).collect();
    assert_eq!(asked, [64_000, 8192, 8192]);
}

#[test]
fn a_model_list_that_cannot_be_loaded_does_not_stop_the_request() {
    let fixture = TestFixture::new("no-model-list");
    fixture.suppress_official_extensions();
    let server = MockWebBackendServer::start(|request| match request.path.as_str() {
        "/models" => WebReply::json(404, &json!({ "error": { "message": "no such page" } })),
        _ if request.body.contains("tool_call_id") => answer("ANSWERED_ANYWAY"),
        _ => WebReply::json(
            200,
            &json!({ "choices": [{ "message": { "tool_calls": [{ "id": "look", "type": "function", "function": { "name": "read", "arguments": "{\"path\":\"AGENTS.md\"}" } }] }, "finish_reason": "tool_calls" }] }),
        ),
    });
    fixture.install_provider("mocklist", "mock", &server.base_url(), "", Some("/models"));
    fixture.configure_model_blocking("mock/m1");
    let output = fixture.run_exec(&["--json", "question"]);
    assert_eq!(final_text(&output), "ANSWERED_ANYWAY");
    let notices = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        notices.matches("no model list of mock").count(),
        1,
        "{notices}"
    );
    assert!(notices.contains("no such page"), "{notices}");
    assert_eq!(server.requests_to("GET", "/models").len(), 1);
}

#[test]
fn a_failure_shows_the_reason_behind_a_gateway_and_marks_what_it_leaves_out() {
    let reason = format!(
        "{} REASON_AT_THE_END {}",
        "x".repeat(2000),
        "y".repeat(3000)
    );
    let shown = failure_shown_for(
        "long-failure",
        WebReply::json(
            400,
            &json!({ "error": {
                "message": "Provider returned error",
                "metadata": { "raw": json!({ "error": { "message": reason } }).to_string() },
            } }),
        ),
    );
    assert!(shown.contains("Provider returned error: x"), "{shown}");
    assert!(shown.contains("REASON_AT_THE_END"), "{shown}");
    assert!(shown.contains("yy…"), "{shown}");
}

#[test]
fn a_failure_with_a_web_page_shows_its_title() {
    let shown = failure_shown_for(
        "web-page-failure",
        WebReply::raw_json(
            404,
            "<!DOCTYPE html><html><head><title>Not Found</title></head><body>LONG_PAGE</body></html>",
        )
        .with_header("content-type", "text/html"),
    );
    assert!(shown.contains("HTTP 404: Not Found"), "{shown}");
    assert!(!shown.contains("LONG_PAGE"), "{shown}");
}

#[test]
fn an_answer_without_an_end_is_given_up_and_not_asked_for_again() {
    const MIB: usize = 1024 * 1024;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let sent = Arc::new(AtomicUsize::new(0));
    let requests = Arc::new(AtomicUsize::new(0));
    let (counted, asked) = (Arc::clone(&sent), Arc::clone(&requests));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            asked.fetch_add(1, Ordering::SeqCst);
            let _ = stream.read(&mut [0; 64 * 1024]);
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\ndata: ");
            let part = vec![b'x'; MIB];
            while counted.load(Ordering::SeqCst) < 400 && stream.write_all(&part).is_ok() {
                counted.fetch_add(1, Ordering::SeqCst);
            }
        }
    });
    let fixture = TestFixture::new("endless-answer");
    fixture.configured_mock_server(&format!("http://{address}"));
    let output = fixture.run_exec_raw(&["question"], None, &[]);
    let shown = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && shown.contains("256 MiB"),
        "{shown}"
    );
    assert!((256..300).contains(&sent.load(Ordering::SeqCst)));
    assert_eq!(requests.load(Ordering::SeqCst), 1);
}

#[test]
fn a_tool_call_cut_before_its_arguments_is_not_run() {
    let fixture = TestFixture::new("cut-before-arguments");
    fixture.suppress_official_extensions();
    let server = MockWebBackendServer::start(|request| {
        if request.body.contains("tool_result") {
            return message_with(
                &json!({ "type": "text", "text": "" }),
                &json!({ "type": "text_delta", "text": "IN_PARTS" }),
                "end_turn",
            );
        }
        message_with(
            &json!({ "type": "tool_use", "id": "start", "name": "subagent", "input": {} }),
            &json!({ "type": "input_json_delta", "partial_json": "" }),
            "max_tokens",
        )
    });
    install_auth_provider(
        &fixture,
        &server.base_url(),
        "[provider.auth]\nkind = \"none\"",
        "messages",
    );
    fixture.configure_model_blocking("mock/m1");
    let output = fixture.run_exec(&["--json", "question"]);
    assert_eq!(final_text(&output), "IN_PARTS");
    let answered = server.requests()[1].json()["messages"].to_string();
    assert!(answered.contains("several smaller calls"), "{answered}");
}
