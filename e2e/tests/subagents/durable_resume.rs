use lh_e2e::fixtures::{TestFixture, query_i64s, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::{Value, json};

#[test]
fn subagent_resume_continues_completed_child_and_rejects_agent_mismatch() {
    let fixture = TestFixture::new("subagent-durable-resume");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "spawn-1".to_owned(),
                name: "subagent".to_owned(),
                args: json!({ "agent": "explore", "task": "remember token ZETA42", "description": "initial explore" }),
            },
            MockTurnReply::Text {
                text: "INITIAL_CHILD_DONE".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "parent got initial child".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let first = fixture.run_exec(&["--json", "--allow-mutations", "spawn explore child"]);
    let session_id = serde_json::from_slice::<Value>(&first.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let session_db = fixture.sessions_dir().join(format!("{session_id}.db"));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let child_id =
        rt.block_on(query_strings(&session_db, "SELECT child_id FROM child_run"))[0].clone();

    let resume_server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "mismatch-1".to_owned(),
                name: "subagent".to_owned(),
                args: json!({ "action": "resume", "child_id": child_id, "agent": "general", "task": "wrong agent" }),
            },
            MockTurnReply::ToolCall {
                call_id: "resume-ok".to_owned(),
                name: "subagent".to_owned(),
                args: json!({ "action": "resume", "child_id": child_id, "task": "repeat the token" }),
            },
            MockTurnReply::Text {
                text: "RESUMED_CHILD_ZETA42".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "parent resumed child".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&resume_server.base_url());
    fixture.run_exec(&[
        "--json",
        "--allow-mutations",
        "--session",
        &session_id,
        "resume child",
    ]);

    let mismatch_out = tool_output(&resume_server, "mismatch-1");
    assert!(
        mismatch_out.contains("belongs to agent explore, not general"),
        "mismatch: {mismatch_out}"
    );
    let resume_out = tool_output(&resume_server, "resume-ok");
    assert!(
        resume_out.contains("RESUMED_CHILD_ZETA42"),
        "resume out: {resume_out}"
    );
    assert!(
        resume_server
            .captured_requests()
            .iter()
            .any(|body| body.contains("ZETA42") && body.contains("repeat the token"))
    );
    let attempts = rt.block_on(query_i64s(
        &session_db,
        &format!("SELECT attempt FROM child_run WHERE child_id = '{child_id}'"),
    ));
    assert!(
        attempts[0] >= 2,
        "expected incremented attempt after resume: {attempts:?}"
    );
}
