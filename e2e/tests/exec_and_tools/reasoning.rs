use std::fs;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

use super::install_auth_provider;

#[test]
fn exec_recovers_from_malformed_tool_arguments() {
    let fixture = TestFixture::new("malformed-recovery");
    fixture.suppress_official_extensions();
    fs::write(fixture.root.join("marker.txt"), "marker-present\n").unwrap();
    let read_arguments = "{\n    \"path\": \"marker.txt\"\n}";
    let malformed_write = "{\"path\":\"wrong.txt\",\"content\":\"not written\"";
    let frame = json!({
        "choices": [{
            "delta": {
                "tool_calls": [
                    { "index": 0, "id": "malformed-ask", "function": { "name": "ask", "arguments": "" } },
                    { "index": 1, "id": "malformed-write", "function": { "name": "write", "arguments": malformed_write } },
                    { "index": 2, "id": "valid-read", "function": { "name": "read", "arguments": read_arguments } }
                ]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": { "prompt_tokens": 20, "completion_tokens": 8 }
    });
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: format!("data: {frame}\n\ndata: [DONE]\n\n"),
            },
            MockTurnReply::Text {
                text: "Recovered safely.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "Resume recovered safely.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");

    let first = fixture.run_exec(&[
        "--json",
        "--allow-mutations",
        "Recover from malformed calls",
    ]);
    let first_json: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(first_json["final_text"], "Recovered safely.");
    assert!(!fixture.root.join("wrong.txt").exists());
    let session_id = first_json["session_id"].as_str().unwrap();

    let resumed = fixture.run_exec(&["--json", "--session", session_id, "Continue"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&resumed.stdout).unwrap()["final_text"],
        "Resume recovered safely."
    );

    let bodies = server.recorded_json_requests();
    assert_eq!(bodies.len(), 3);
    for body_index in [1, 2] {
        let messages = bodies[body_index]["messages"].as_array().unwrap();
        for (call_id, expected_args) in [
            ("malformed-ask", "{}"),
            ("malformed-write", "{}"),
            ("valid-read", read_arguments),
        ] {
            let call = messages
                .iter()
                .flat_map(|m| {
                    m.get("tool_calls")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                })
                .find(|c| c["id"] == call_id)
                .unwrap();
            assert_eq!(
                call["function"]["arguments"].as_str().unwrap(),
                expected_args
            );
        }
        for call_id in ["malformed-ask", "malformed-write"] {
            assert!(messages.iter().any(|m| {
                m["role"] == "tool"
                    && m["tool_call_id"] == call_id
                    && m["content"]
                        .as_str()
                        .unwrap_or_default()
                        .contains("arguments are missing or malformed JSON")
            }));
        }
        assert!(messages.iter().any(|m| {
            m["role"] == "tool"
                && m["tool_call_id"] == "valid-read"
                && m["content"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("marker-present")
        }));
    }
}

#[test]
fn exec_replays_malformed_responses_arguments_as_empty_object() {
    let fixture = TestFixture::new("responses-malformed");
    fixture.suppress_official_extensions();
    let first_sse = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        json!({ "type": "response.output_item.done", "item": { "type": "function_call", "call_id": "responses-malformed-read", "name": "read", "arguments": "{\"path\":\"responses-marker.txt\"" } }),
        json!({ "type": "response.completed", "response": { "usage": { "input_tokens": 20, "output_tokens": 8 } } }),
    );
    let second_sse = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        json!({ "type": "response.output_item.done", "item": { "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": "Responses recovered." }] } }),
        json!({ "type": "response.completed", "response": { "usage": { "input_tokens": 24, "output_tokens": 4 } } }),
    );
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: first_sse,
            },
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: second_sse,
            },
        ],
        "ALLOW",
    );
    install_auth_provider(
        &fixture,
        &server.base_url(),
        "[provider.auth]\nkind = \"none\"\n",
        "responses",
    );
    fixture.configure_model_blocking("mock/m1");

    let output = fixture.run_exec(&["--json", "Recover responses replay"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["final_text"],
        "Responses recovered."
    );
    let bodies = server.recorded_json_requests();
    let input = bodies[1]["input"].as_array().unwrap();
    let call = input
        .iter()
        .find(|item| item["type"] == "function_call")
        .unwrap();
    assert_eq!(call["call_id"], "responses-malformed-read");
    assert_eq!(call["arguments"], "{}");
    let output_item = input
        .iter()
        .find(|item| item["type"] == "function_call_output")
        .unwrap();
    assert!(
        output_item["output"]
            .as_str()
            .unwrap_or_default()
            .contains("arguments are missing or malformed JSON")
    );
}

const REASONING_KEYS: &[&str] = &[
    "reasoning",
    "reasoning_content",
    "reasoning_text",
    "reasoning_details",
    "reasoning_opaque",
];

fn build_native_thinking_server() -> MockLlmServer {
    let frame1 = json!({ "choices": [{ "delta": { "reasoning": "DUPLICATE_VISIBLE_THOUGHT", "reasoning_details": [{ "type": "reasoning.text", "index": 0, "id": "summary-a", "text": "first " }, { "type": "reasoning.encrypted", "index": 1, "id": "opaque-a", "data": "opaque-bytes" }] }, "finish_reason": Value::Null }] });
    let frame2 = json!({ "choices": [{ "delta": { "reasoning_details": [{ "type": "reasoning.text", "index": 0, "id": "summary-a", "text": "second", "signature": "signed-detail" }, { "type": "reasoning.text", "index": 2, "id": "summary-b", "text": "Independent." }] }, "finish_reason": Value::Null }] });
    let frame3 = json!({ "choices": [{ "delta": { "content": "Let me check.", "tool_calls": [{ "index": 0, "id": "read-first", "function": { "name": "read", "arguments": json!({ "path": "note.txt" }).to_string() } }, { "index": 1, "id": "read-second", "function": { "name": "read", "arguments": json!({ "path": "second.txt" }).to_string() } }] }, "finish_reason": "tool_calls" }], "usage": { "prompt_tokens": 20, "completion_tokens": 9 } });
    let second_json = json!({ "choices": [{ "message": { "role": "assistant", "content": "Files read.", "reasoning_text": "RAW_REPLAY" }, "finish_reason": "stop" }], "usage": { "prompt_tokens": 24, "completion_tokens": 4 } }).to_string();
    MockLlmServer::start(
        vec![
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: format!(
                    "data: {frame1}\n\ndata: {frame2}\n\ndata: {frame3}\n\ndata: [DONE]\n\n"
                ),
            },
            MockTurnReply::Raw {
                content_type: "application/json",
                payload: second_json,
            },
            MockTurnReply::Text {
                text: "Same model continued.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "Other model continued.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    )
}

fn assert_no_reasoning_leaked(messages: &[Value], context: &str) {
    for msg in messages.iter().filter(|m| m["role"] == "assistant") {
        for key in REASONING_KEYS {
            assert!(msg.get(*key).is_none(), "{context} leaked {key}: {msg}");
        }
    }
}

#[test]
fn exec_replays_native_thinking_to_its_source_model_only() {
    let fixture = TestFixture::new("reasoning-replay");
    fixture.suppress_official_extensions();
    fs::write(fixture.root.join("note.txt"), "alpha line\n").unwrap();
    fs::write(fixture.root.join("second.txt"), "beta line\n").unwrap();
    let server = build_native_thinking_server();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let first = fixture.run_exec(&["--json", "Read both files"]);
    let session_id = serde_json::from_slice::<Value>(&first.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        serde_json::from_slice::<Value>(
            &fixture
                .run_exec(&["--json", "--session", &session_id, "Continue same"])
                .stdout
        )
        .unwrap()["final_text"],
        "Same model continued."
    );
    assert_eq!(
        serde_json::from_slice::<Value>(
            &fixture
                .run_exec(&[
                    "--json",
                    "--session",
                    &session_id,
                    "--model",
                    "mock/m2",
                    "Continue other"
                ])
                .stdout
        )
        .unwrap()["final_text"],
        "Other model continued."
    );

    let bodies = server.recorded_json_requests();
    let same_messages = bodies[1]["messages"].as_array().unwrap();
    let call_turn = same_messages
        .iter()
        .find(|m| m.get("tool_calls").is_some())
        .unwrap();
    assert_eq!(call_turn["reasoning_details"][0]["text"], "first second");
    assert_eq!(call_turn["reasoning_details"][1]["data"], "opaque-bytes");
    let continued_messages = bodies[2]["messages"].as_array().unwrap();
    assert!(continued_messages.contains(
        &json!({ "role": "assistant", "content": "Files read.", "reasoning_text": "RAW_REPLAY" })
    ));
    let other_messages = bodies[3]["messages"].as_array().unwrap();
    assert_eq!(bodies[3]["model"], "m2");
    assert_no_reasoning_leaked(other_messages, "other-model");

    let replacement = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "Replacement endpoint continued.".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&replacement.base_url());
    fixture.run_exec(&["--json", "--session", &session_id, "Continue replacement"]);
    let rep_msgs = replacement.recorded_json_requests()[0]["messages"]
        .as_array()
        .unwrap()
        .clone();
    assert_no_reasoning_leaked(&rep_msgs, "replacement");
}

#[test]
fn exec_responses_streams_persists_replays_reasoning_and_logs_protocol() {
    let fixture = TestFixture::new("responses-reasoning");
    fixture.suppress_official_extensions();
    let first_sse = format!(
        "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        json!({ "type": "response.output_item.added", "output_index": 0, "item": { "id": "rs_open_1", "type": "reasoning", "summary": [], "content": [] } }),
        json!({ "type": "response.reasoning_text.delta", "output_index": 0, "item_id": "rs_open_1", "delta": "Checking workspace files." }),
        json!({ "type": "response.output_item.done", "output_index": 0, "item": { "id": "rs_open_1", "type": "reasoning", "summary": [], "content": [{ "type": "reasoning_text", "text": "Checking workspace files." }] } }),
        json!({ "type": "response.output_item.added", "output_index": 1, "item": { "id": "fc_1", "type": "function_call", "call_id": "call-1", "name": "read", "arguments": "" } }),
        json!({ "type": "response.function_call_arguments.delta", "output_index": 1, "delta": "{\"path\":\"AGENTS.md\"}" }),
        json!({ "type": "response.output_item.done", "output_index": 1, "item": { "id": "fc_1", "type": "function_call", "call_id": "call-1", "name": "read", "arguments": "{\"path\":\"AGENTS.md\"}" } }),
        json!({ "type": "response.completed", "response": { "usage": { "input_tokens": 30, "output_tokens": 20, "output_tokens_details": { "reasoning_tokens": 12 } } } }),
    );
    let second_sse = format!(
        "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        json!({ "type": "response.output_item.added", "output_index": 0, "item": { "id": "rs_enc_2", "type": "reasoning", "summary": [] } }),
        json!({ "type": "response.reasoning_summary_text.delta", "output_index": 0, "item_id": "rs_enc_2", "delta": "Part one." }),
        json!({ "type": "response.reasoning_summary_part.done", "output_index": 0, "item_id": "rs_enc_2" }),
        json!({ "type": "response.reasoning_summary_text.delta", "output_index": 0, "item_id": "rs_enc_2", "delta": "Part two." }),
        json!({ "type": "response.output_item.done", "output_index": 0, "item": { "id": "rs_enc_2", "type": "reasoning", "summary": [{ "type": "summary_text", "text": "Part one." }, { "type": "summary_text", "text": "Part two." }] } }),
        json!({ "type": "response.output_text.delta", "delta": "All inspected." }),
        json!({ "type": "response.output_item.done", "output_index": 1, "item": { "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": "All inspected." }] } }),
        json!({ "type": "response.completed", "response": { "output": [{ "id": "rs_enc_2", "type": "reasoning", "encrypted_content": "enc-backfill-2" }], "usage": { "input_tokens": 50, "output_tokens": 18, "output_tokens_details": { "reasoning_tokens": 8 } } } }),
    );
    let third_sse = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        json!({ "type": "response.output_item.done", "output_index": 0, "item": { "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": "Follow-up done." }] } }),
        json!({ "type": "response.completed", "response": { "usage": { "input_tokens": 60, "output_tokens": 5 } } }),
    );
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: first_sse,
            },
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: second_sse,
            },
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: third_sse,
            },
        ],
        "ALLOW",
    );
    install_auth_provider(
        &fixture,
        &server.base_url(),
        "[provider.auth]\nkind = \"none\"\n",
        "responses",
    );
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_key("thinking", "1");

    let first_run = fixture.run_exec(&["--json", "Inspect AGENTS.md"]);
    let session_id = serde_json::from_slice::<Value>(&first_run.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    fixture.run_exec(&["--json", "--session", &session_id, "Continue"]);

    let bodies = server.recorded_json_requests();
    assert_eq!(
        bodies[0]["reasoning"],
        json!({ "effort": "high", "summary": "auto" })
    );
    assert_eq!(bodies[0]["include"], json!(["reasoning.encrypted_content"]));
    let second_input = bodies[1]["input"].as_array().unwrap();
    assert!(
        second_input
            .iter()
            .any(|i| i["type"] == "reasoning" && i["id"] == "rs_open_1")
    );
    let third_input = bodies[2]["input"].as_array().unwrap();
    assert!(third_input.iter().any(|i| i["type"] == "reasoning"
        && i["id"] == "rs_enc_2"
        && i["encrypted_content"] == "enc-backfill-2"));

    let debug_text =
        fs::read_to_string(fixture.session_dir(&session_id).join("debug.jsonl")).unwrap();
    let provider_events: Vec<Value> = debug_text
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|e| e["kind"] == "provider_requested")
        .collect();
    assert!(provider_events.len() >= 3);
    for event in provider_events {
        assert_eq!(event["protocol"], "responses");
        assert_eq!(event["thinking_level"], "high");
    }
}
