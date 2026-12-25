use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::wait_for;
use serde_json::{Value, json};

fn text(reply: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: reply.to_owned(),
        delay_ms: 0,
    }
}

fn stream_with_usage(delta: &Value, finish_reason: &str, prompt_tokens: u64) -> MockTurnReply {
    MockTurnReply::Raw {
        content_type: "text/event-stream",
        payload: format!(
            "data: {}\n\ndata: [DONE]\n\n",
            json!({
                "choices": [{ "delta": delta, "finish_reason": finish_reason }],
                "usage": { "prompt_tokens": prompt_tokens, "completion_tokens": 7 }
            })
        ),
    }
}

fn delegate_and_answer() -> Vec<MockTurnReply> {
    vec![
        MockTurnReply::ToolCall {
            call_id: "parent-spawn".to_owned(),
            name: "subagent".to_owned(),
            args: json!({
                "action": "spawn",
                "agent": "explore",
                "task": "read the notes",
                "description": "read the notes"
            }),
        },
        MockTurnReply::ToolCall {
            call_id: "child-read".to_owned(),
            name: "read".to_owned(),
            args: json!({ "path": "child-notes.txt" }),
        },
        stream_with_usage(&json!({ "content": "CHILD_REPORT" }), "stop", 9_000),
        text("PARENT_ANSWER"),
    ]
}

fn delegating_fixture(tag: &str, server: &MockLlmServer) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_scoped_value("approval.mode", "yolo", WriteScope::Project);
    std::fs::write(fixture.root.join("child-notes.txt"), "the notes\n").unwrap();
    fixture
}

#[test]
fn the_steps_of_a_subagent_stay_out_of_the_conversation_that_started_it() {
    let server = MockLlmServer::start_texts(delegate_and_answer());
    let fixture = delegating_fixture("subagent-parent-view", &server);
    let mut pty = fixture.spawn_tui(120, 36);
    wait_for(&mut pty, "Quick Start");
    pty.write("delegate\r").unwrap();
    let screen = wait_for(&mut pty, "PARENT_ANSWER");
    assert!(!screen.contains("child-notes.txt"), "{screen}");
    assert_eq!(server.request_count(), 4, "{screen}");
    wait_for(&mut pty, "ctx 0% 17/33k");
}

#[test]
fn exec_events_tell_the_steps_of_a_subagent_from_the_steps_of_the_run() {
    let server = MockLlmServer::start_texts(delegate_and_answer());
    let fixture = delegating_fixture("subagent-exec-events", &server);
    let run = fixture.run_exec(&["--jsonl", "--allow-mutations", "delegate"]);
    let events: Vec<Value> = String::from_utf8_lossy(&run.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let calls: Vec<&str> = events
        .iter()
        .filter(|event| event["type"] == "tool")
        .map(|event| event["call_id"].as_str().unwrap())
        .collect();
    assert_eq!(calls, ["parent-spawn", "parent-spawn"], "{events:?}");
    let requests: Vec<&str> = events
        .iter()
        .filter(|event| event["type"] == "usage")
        .map(|event| event["kind"].as_str().unwrap())
        .collect();
    assert_eq!(requests, ["turn", "child", "child", "turn"], "{events:?}");
    let result = events.last().unwrap();
    assert_eq!(result["usage"]["uncached_input"], 14 + 14 + 9000 + 12);
}

#[test]
fn the_summary_that_a_subagent_needs_is_counted_as_well() {
    let long_answer = "many words of an answer ".repeat(1_400);
    let server = MockLlmServer::start_texts(vec![
        delegate_and_answer().remove(0),
        stream_with_usage(
            &json!({
                "content": long_answer,
                "tool_calls": [{
                    "index": 0,
                    "id": "child-read",
                    "function": {
                        "name": "read",
                        "arguments": "{\"path\":\"child-notes.txt\"}"
                    }
                }]
            }),
            "tool_calls",
            12_000,
        ),
        stream_with_usage(&json!({ "content": "CHILD_REPORT" }), "stop", 30_000),
        text("SHORT_SUMMARY"),
        text("PARENT_ANSWER"),
    ]);
    let fixture = delegating_fixture("subagent-summary-tokens", &server);
    let run = fixture.run_exec(&["--json", "--allow-mutations", "delegate"]);
    let result: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(server.request_count(), 5, "{result}");
    assert_eq!(
        result["usage"]["uncached_input"],
        14 + 12_000 + 30_000 + 12 + 12,
        "{result}"
    );
}
