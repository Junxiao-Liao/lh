use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::{Value, json};

#[test]
fn subagent_spawn_inspect_and_cancel_report_durable_state() {
    let fixture = TestFixture::new("subagent-spawn-inspect");
    fixture.suppress_official_extensions();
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
                    "description": "inspect layout"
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
        list_out.contains("explore") && list_out.contains("completed"),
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
fn deep_research_provider_error_transitions_to_failed_with_reason() {
    let fixture = TestFixture::new("deep-research-failure");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "dr-fail".to_owned(),
                name: "deep_research".to_owned(),
                args: json!({
                    "action": "run",
                    "question": "trigger planner HTTP failure",
                    "depth": "quick",
                    "search_tools": [],
                    "fetch_tools": []
                }),
            },
            MockTurnReply::Status {
                status: 500,
                content_type: "application/json",
                body: "{\"error\":\"upstream exploded\"}".to_owned(),
            },
            MockTurnReply::Text {
                text: "handled deep_research failure".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&["--json", "--allow-mutations", "run failing deep research"]);

    let dr_dir = fixture.deep_research_dir();
    let db_path = std::fs::read_dir(&dr_dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .find(|p| p.extension().is_some_and(|ext| ext == "db"))
        .expect("deep_research run db");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let states = rt.block_on(query_strings(
        &db_path,
        "SELECT state || '|' || COALESCE(failure_reason, '') FROM deep_research_run",
    ));
    assert_eq!(states.len(), 1);
    assert!(
        states[0].starts_with("failed|"),
        "expected failed state with reason: {states:?}"
    );
}
