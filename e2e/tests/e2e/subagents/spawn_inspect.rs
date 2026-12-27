use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::{Value, json};

#[test]
fn subagent_spawn_inspect_and_cancel_report_durable_state() {
    let fixture = TestFixture::new("subagent-spawn-inspect");
    fixture.suppress_official_extensions();
    let label = "read the layout of the repository ".repeat(5);
    let label = label.trim();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "sub-inspect-empty".to_owned(),
                name: "subagent".to_owned(),
                args: json!({ "action": "inspect" }),
            },
            MockTurnReply::ToolCall {
                call_id: "sub-spawn-1".to_owned(),
                name: "subagent".to_owned(),
                args: json!({
                    "action": "spawn",
                    "agent": "explore",
                    "task": "check repo layout",
                    "description": label
                }),
            },
            MockTurnReply::Text {
                text: "CHILD_LAYOUT_OK".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::ToolCall {
                call_id: "sub-inspect-list".to_owned(),
                name: "subagent".to_owned(),
                args: json!({ "action": "inspect" }),
            },
            MockTurnReply::Text {
                text: "spawn and inspect complete".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let run = fixture.run_exec(&["--json", "--allow-mutations", "exercise subagent inspect"]);
    let session_id = serde_json::from_slice::<Value>(&run.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();

    assert!(
        tool_output(&server, "sub-inspect-empty")
            .contains("No subagents recorded in this session.")
    );
    assert!(tool_output(&server, "sub-spawn-1").contains("CHILD_LAYOUT_OK"));
    let list_out = tool_output(&server, "sub-inspect-list");
    assert!(
        list_out.contains("explore") && list_out.contains("completed") && list_out.contains(label),
        "inspect list: {list_out}"
    );

    let rt = tokio::runtime::Runtime::new().unwrap();
    let child_ids = rt.block_on(query_strings(
        &fixture.sessions_dir().join(format!("{session_id}.db")),
        "SELECT child_id FROM child_run WHERE state = 'completed' AND resumable = 1",
    ));
    assert_eq!(
        child_ids.len(),
        1,
        "expected 1 resumable completed child: {child_ids:?}"
    );
}

#[test]
fn a_model_that_is_in_no_list_works_for_subagents_too() {
    let fixture = TestFixture::new("subagent-unlisted-model");
    fixture.suppress_official_extensions();
    let spawn = |call_id: &str, model: Option<&str>| MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "subagent".to_owned(),
        args: json!({
            "action": "spawn", "agent": "explore", "task": "look", "description": "look",
            "model": model,
        }),
    };
    let text = |text: &str| MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    };
    let server = MockLlmServer::start(
        vec![
            spawn("same-model", None),
            text("CHILD_ANSWER"),
            spawn("unknown-provider", Some("nowhere/m1")),
            text("done"),
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/unlisted");
    fixture.run_exec(&["--json", "--allow-mutations", "delegate"]);
    let answered = tool_output(&server, "same-model");
    assert!(answered.contains("CHILD_ANSWER"), "{answered}");
    let refused = tool_output(&server, "unknown-provider");
    assert!(
        refused.contains("model nowhere/m1: unknown provider nowhere"),
        "{refused}"
    );
}
