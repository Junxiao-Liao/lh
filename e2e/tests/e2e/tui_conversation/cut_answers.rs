use lh_e2e::failure_details::ShownCommand;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::wait_for;
use serde_json::json;

use super::{fixture_with, open, reopen, text, wait_for_end_of_turn};

fn answer_without_an_end(part: &str) -> MockTurnReply {
    stream(&[json!({ "choices": [{ "delta": { "content": part }, "finish_reason": null }] })])
}

fn stream(events: &[serde_json::Value]) -> MockTurnReply {
    MockTurnReply::Raw {
        content_type: "text/event-stream",
        payload: events
            .iter()
            .map(|event| format!("data: {event}\n\n"))
            .collect(),
    }
}

#[test]
fn an_answer_that_was_cut_off_is_asked_for_again_and_shown_once() {
    let server = MockLlmServer::start_texts(vec![
        answer_without_an_end("HALF_ANSWER of the model"),
        text("WHOLE_ANSWER"),
    ]);
    let fixture = fixture_with("cut-answer", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("question\r").unwrap();
    let live = wait_for_end_of_turn(&mut pty, "WHOLE_ANSWER");
    assert!(!live.contains("HALF_ANSWER"), "{live}");
    assert_eq!(server.request_count(), 2);

    drop(pty);
    let mut pty = reopen(&fixture, 100, 30);
    let resumed = wait_for(&mut pty, "WHOLE_ANSWER");
    assert!(!resumed.contains("HALF_ANSWER"), "{resumed}");
}

#[test]
fn an_answer_that_never_completes_fails_the_run() {
    let server = MockLlmServer::start_texts(
        (0..4)
            .map(|_| answer_without_an_end("HALF_ANSWER"))
            .collect(),
    );
    let fixture = fixture_with("cut-answers", &server);
    let output = fixture
        .command(&["exec", "question"])
        .shown_output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{errors}");
    assert!(
        errors.contains("the connection closed before the answer was complete"),
        "{errors}"
    );
}

#[test]
fn an_answer_that_hit_the_output_limit_says_so() {
    let server = MockLlmServer::start_texts(vec![stream(&[
        json!({ "choices": [{ "delta": { "content": "LONG_ANSWER" }, "finish_reason": null }] }),
        json!({ "choices": [{ "delta": {}, "finish_reason": "length" }] }),
    ])]);
    let fixture = fixture_with("limited-answer", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("question\r").unwrap();
    wait_for_end_of_turn(&mut pty, "LONG_ANSWER");
    wait_for(&mut pty, "output limit of the model");
}

#[test]
fn a_tool_call_that_was_cut_at_the_output_limit_is_explained() {
    let server = MockLlmServer::start_texts(vec![
        stream(&[json!({ "choices": [{
            "delta": { "tool_calls": [{
                "index": 0,
                "id": "long-write",
                "function": { "name": "write", "arguments": "{\"path\":\"long.txt\",\"content\":\"only the st" }
            }] },
            "finish_reason": "length"
        }] })]),
        text("IN_PARTS"),
    ]);
    let fixture = fixture_with("cut-tool-call", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("write a long file\r").unwrap();
    let screen = wait_for_end_of_turn(&mut pty, "IN_PARTS");
    assert!(screen.contains("output limit of the model"), "{screen}");
    let answered = server.recorded_json_requests()[1]["messages"].to_string();
    assert!(answered.contains("several smaller calls"), "{answered}");
    assert!(!fixture.root.join("long.txt").exists());
}
