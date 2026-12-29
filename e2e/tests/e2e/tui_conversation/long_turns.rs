use std::fs;

use lh_e2e::fixtures::{MockWebBackendServer, WebReply};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{wait_for, wait_for_screen};
use serde_json::{Value, json};

use super::{fixture_with, open, text, tool_call, wait_for_end_of_turn};

fn read(call_id: &str) -> MockTurnReply {
    tool_call(call_id, "read", json!({ "path": "notes.txt" }))
}

fn read_after(call_id: &str, prompt_tokens: u64) -> MockTurnReply {
    let frame = json!({
        "choices": [{
            "delta": { "tool_calls": [{
                "index": 0,
                "id": call_id,
                "function": { "name": "read", "arguments": "{\"path\":\"notes.txt\"}" }
            }] },
            "finish_reason": "tool_calls"
        }],
        "usage": { "prompt_tokens": prompt_tokens, "completion_tokens": 10 }
    });
    MockTurnReply::Raw {
        content_type: "text/event-stream",
        payload: format!("data: {frame}\n\ndata: [DONE]\n\n"),
    }
}

fn context_is_full() -> MockTurnReply {
    MockTurnReply::Status {
        status: 400,
        content_type: "application/json",
        body: json!({ "error": {
            "message": "the prompt is longer than the context",
            "code": "context_length_exceeded"
        } })
        .to_string(),
    }
}

fn conversation(request: &Value) -> String {
    request["messages"].to_string()
}

#[test]
fn a_turn_that_fills_the_context_is_summarized_and_goes_on() {
    let server = MockLlmServer::start_texts(vec![
        read_after("first-read", 2_000),
        read_after("second-read", 14_000),
        text("SHORT_SUMMARY"),
        text("WORK_DONE"),
    ]);
    let fixture = fixture_with("full-turn", &server);
    fs::write(
        fixture.root.join("notes.txt"),
        "a longer line of notes\n".repeat(1_900),
    )
    .unwrap();
    let mut pty = open(&fixture, 100, 30);
    pty.write("read the notes twice\r").unwrap();
    let screen = wait_for_end_of_turn(&mut pty, "WORK_DONE");
    assert!(
        screen.contains("compacted · older messages summarized") && !screen.contains('✗'),
        "{screen}"
    );
    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 4);
    let continued = conversation(&requests[3]);
    assert!(
        continued.contains("SHORT_SUMMARY")
            && continued.contains("second-read")
            && !continued.contains("first-read"),
        "{continued}"
    );
}

#[test]
fn a_request_that_the_provider_finds_too_long_is_sent_again_with_a_summary() {
    let server = MockLlmServer::start_texts(vec![
        read("only-read"),
        context_is_full(),
        text("SHORT_SUMMARY"),
        text("WORK_DONE"),
    ]);
    let fixture = fixture_with("context-refused", &server);
    fs::write(
        fixture.root.join("notes.txt"),
        "a line of notes\n".repeat(200),
    )
    .unwrap();
    let mut pty = open(&fixture, 100, 30);
    pty.write("read the notes\r").unwrap();
    let screen = wait_for_end_of_turn(&mut pty, "WORK_DONE");
    assert!(!screen.contains('✗'), "{screen}");
    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 4);
    assert!(conversation(&requests[3]).contains("SHORT_SUMMARY"));
}

#[test]
fn a_context_that_stays_too_long_after_a_summary_ends_the_turn() {
    let server = MockLlmServer::start_texts(vec![
        read("only-read"),
        context_is_full(),
        text("SHORT_SUMMARY"),
        context_is_full(),
    ]);
    let fixture = fixture_with("context-refused-twice", &server);
    fs::write(
        fixture.root.join("notes.txt"),
        "a line of notes\n".repeat(200),
    )
    .unwrap();
    let mut pty = open(&fixture, 100, 30);
    pty.write("question\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("longer than the context") && !screen.contains("running"),
        "the reason of the provider",
    );
    assert_eq!(server.request_count(), 4);
}

#[test]
fn a_second_refusal_for_length_summarizes_the_latest_step_too() {
    let server = MockLlmServer::start_texts(vec![
        read("long-read"),
        tool_call("short-read", "read", json!({ "path": "short.txt" })),
        context_is_full(),
        text("FIRST_SUMMARY"),
        context_is_full(),
        text("SECOND_SUMMARY"),
        text("WORK_DONE"),
    ]);
    let fixture = fixture_with("context-refused-until-short", &server);
    fs::write(
        fixture.root.join("notes.txt"),
        "a line of notes\n".repeat(400),
    )
    .unwrap();
    fs::write(fixture.root.join("short.txt"), "one line\n").unwrap();
    let mut pty = open(&fixture, 100, 30);
    pty.write("read both files\r").unwrap();
    let screen = wait_for_end_of_turn(&mut pty, "WORK_DONE");
    assert!(!screen.contains('✗'), "{screen}");
    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 7);
    let after_the_first = conversation(&requests[4]);
    assert!(
        after_the_first.contains("FIRST_SUMMARY") && after_the_first.contains("short-read"),
        "{after_the_first}"
    );
    let after_the_second = conversation(&requests[6]);
    assert!(
        after_the_second.contains("SECOND_SUMMARY") && !after_the_second.contains("short-read"),
        "{after_the_second}"
    );
}

#[test]
fn a_failed_summary_is_tried_again_a_few_steps_later() {
    let summary_is_refused = MockTurnReply::Status {
        status: 400,
        content_type: "application/json",
        body: json!({ "error": { "message": "no summary now" } }).to_string(),
    };
    let server = MockLlmServer::start_texts(vec![
        read_after("read-1", 2_000),
        read_after("read-2", 25_000),
        summary_is_refused,
        read_after("read-3", 25_000),
        read_after("read-4", 25_000),
        read_after("read-5", 25_000),
        read_after("read-6", 25_000),
        text("LATER_SUMMARY"),
        text("WORK_DONE"),
    ]);
    let fixture = fixture_with("summary-later", &server);
    fs::write(
        fixture.root.join("notes.txt"),
        "a longer line of notes\n".repeat(1_900),
    )
    .unwrap();
    let mut pty = open(&fixture, 100, 30);
    pty.write("read the notes again and again\r").unwrap();
    wait_for_end_of_turn(&mut pty, "WORK_DONE");
    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 9);
    assert!(conversation(&requests[8]).contains("LATER_SUMMARY"));
}

#[test]
fn a_model_with_an_unknown_window_is_summarized_at_the_configured_size() {
    let server = MockLlmServer::start_texts(vec![
        read_after("first-read", 2_000),
        read_after("second-read", 14_000),
        text("SHORT_SUMMARY"),
        text("WORK_DONE"),
    ]);
    let fixture = fixture_with("unknown-window", &MockLlmServer::start_texts(Vec::new()));
    fixture.install_provider(
        "nowindow",
        "plain",
        &server.base_url(),
        "[[provider.models]]\nid = \"family/m1\"\ninput_image = false\n",
        None,
    );
    fixture.configure_model_blocking("plain/family/m1");
    fixture.configure_key("compaction.fallback_context_window", "32768");
    fs::write(
        fixture.root.join("notes.txt"),
        "a longer line of notes\n".repeat(1_900),
    )
    .unwrap();
    let mut pty = open(&fixture, 100, 30);
    pty.write("read the notes twice\r").unwrap();
    wait_for_end_of_turn(&mut pty, "WORK_DONE");
    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 4);
    assert!(conversation(&requests[3]).contains("SHORT_SUMMARY"));
}

#[test]
fn a_conversation_larger_than_one_summary_request_is_summarized_in_parts() {
    const LARGEST_REQUEST: usize = 40_000;
    let long_answer: String = (0..4_000)
        .map(|number| format!("REMARK_{number}\n\n"))
        .collect();
    let server = MockWebBackendServer::start(move |request| {
        let is_summary = request
            .body
            .contains("Summarize so work resumes from this alone.");
        let words = match (is_summary, request.body.len() > LARGEST_REQUEST) {
            (true, true) => {
                return WebReply::json(
                    400,
                    &json!({ "error": { "message": "too long", "code": "context_length_exceeded" } }),
                );
            }
            (true, false) if request.body.contains("SUMMARY_OF_THE_START") => "SUMMARY_OF_ALL",
            (true, false) => "SUMMARY_OF_THE_START",
            _ if request.body.contains("REMARK_") => "SMALL_ANSWER",
            _ if request.body.contains("SUMMARY_OF_ALL") => "AFTER_THE_SUMMARY",
            _ => long_answer.as_str(),
        };
        let frame = json!({
            "choices": [{ "delta": { "content": words }, "finish_reason": "stop" }],
            "usage": { "prompt_tokens": 100, "completion_tokens": 10 }
        });
        WebReply::raw_json(200, format!("data: {frame}\n\ndata: [DONE]\n\n"))
            .with_header("content-type", "text/event-stream")
    });
    let fixture = fixture_with("summary-in-parts", &MockLlmServer::start_texts(Vec::new()));
    fixture.install_mock_provider(&server.base_url());
    let mut pty = open(&fixture, 100, 30);
    pty.write("tell a lot\r").unwrap();
    wait_for_end_of_turn(&mut pty, "REMARK_3999");
    pty.write("tell little\r").unwrap();
    wait_for_end_of_turn(&mut pty, "SMALL_ANSWER");
    pty.write("/compact\r\r").unwrap();
    wait_for(&mut pty, "compacted · older messages summarized");
    pty.write("go on\r").unwrap();
    wait_for_end_of_turn(&mut pty, "AFTER_THE_SUMMARY");
}
