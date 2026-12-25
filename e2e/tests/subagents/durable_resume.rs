use std::time::Duration;

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::{TestFixture, query_i64s, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, request_role_text, tool_output};
use lh_e2e::pty::wait_for;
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

fn refused_request() -> MockTurnReply {
    MockTurnReply::Status {
        status: 400,
        content_type: "application/json",
        body: "{\"error\":{\"message\":\"child request refused\"}}".to_owned(),
    }
}

fn resume_call(child_id: &str) -> String {
    format!("subagent(action=\"resume\", child_id=\"{child_id}\")")
}

#[test]
fn failed_foreground_child_tells_the_parent_how_to_resume_it() {
    let fixture = TestFixture::new("subagent-foreground-failure");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "spawn-failing".to_owned(),
            name: "subagent".to_owned(),
            args: json!({ "agent": "explore", "task": "look around", "description": "failing explore" }),
        },
        refused_request(),
        MockTurnReply::Text {
            text: "parent saw the failure".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let run = fixture.run_exec(&["--json", "--allow-mutations", "spawn explore child"]);
    let session_id = serde_json::from_slice::<Value>(&run.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let child_ids = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(query_strings(
            &fixture.sessions_dir().join(format!("{session_id}.db")),
            "SELECT child_id FROM child_run WHERE state = 'failed' AND resumable = 1",
        ));
    assert_eq!(child_ids.len(), 1, "failed children: {child_ids:?}");

    let output = tool_output(&server, "spawn-failing");
    assert!(output.contains("child request refused"), "{output}");
    assert!(output.contains(&resume_call(&child_ids[0])), "{output}");
}

#[tokio::test]
async fn failed_subtask_report_tells_the_model_how_to_resume_it() {
    let fixture = TestFixture::new("subtask-failure-hint");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![
        refused_request(),
        MockTurnReply::Text {
            text: "noted".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_scoped_async("approval.mode", "yolo", WriteScope::Project)
        .await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    for prompt in ["/subtask explore look around", "what happened?"] {
        let response = client
            .call(
                "session/prompt",
                json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": prompt }] }),
                |_, _| json!({}),
            )
            .await;
        assert_eq!(response["result"]["stopReason"], "end_turn", "{response}");
    }
    let child_ids = query_strings(
        &fixture.sessions_dir().join(format!("{session_id}.db")),
        "SELECT child_id FROM child_run WHERE state = 'failed'",
    )
    .await;
    let request = server.captured_json_requests().pop().unwrap();
    let user_text = request_role_text(&request, "user");
    assert!(user_text.contains("child request refused"), "{user_text}");
    assert!(
        user_text.contains(&resume_call(&child_ids[0])),
        "{user_text}"
    );
    client.close_session(&session_id).await;
    let _ = client.child.kill().await;
}

#[test]
fn quitting_with_a_running_background_child_is_reported_when_the_session_continues() {
    let fixture = TestFixture::new("subagent-quit-notice");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "spawn-background".to_owned(),
            name: "subagent".to_owned(),
            args: json!({ "agent": "explore", "task": "look around", "description": "unfinished explore", "background": true }),
        },
        MockTurnReply::Hold,
        MockTurnReply::Hold,
        MockTurnReply::Text {
            text: "continued".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_scoped_value("approval.mode", "yolo", WriteScope::Project);
    let mut pty = fixture.spawn_tui(120, 32);
    wait_for(&mut pty, "Quick Start");
    pty.write("delegate\r").unwrap();
    server.wait_for_requests(3, Duration::from_secs(8));
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "turn interrupted");
    pty.write("\x03").unwrap();
    pty.write("\x03").unwrap();
    pty.wait_for_exit(Duration::from_secs(8)).unwrap();

    let session_id = fixture
        .session_ids()
        .into_iter()
        .find(|id| !id.starts_with("c-"))
        .unwrap();
    let child_ids = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(query_strings(
            &fixture.sessions_dir().join(format!("{session_id}.db")),
            "SELECT child_id FROM child_run WHERE state = 'interrupted' AND resumable = 1",
        ));
    assert_eq!(child_ids.len(), 1, "interrupted children: {child_ids:?}");
    fixture.run_exec(&["--json", "--session", &session_id, "carry on"]);
    let request = server.captured_json_requests().pop().unwrap();
    let user_text = request_role_text(&request, "user");
    assert!(
        user_text.contains("The session was closed before this subagent finished"),
        "{user_text}"
    );
    assert!(
        user_text.contains(&resume_call(&child_ids[0])),
        "{user_text}"
    );
    server.release_holds();
}
