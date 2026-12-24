use std::{fs, path::Path, time::Duration};

use lh_core::api::config::WriteScope;
use lh_e2e::acp_client::AcpClient;
use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
enum CascadeKind {
    Subagent,
    DynamicWorkflow,
    DeepResearch,
}

impl CascadeKind {
    fn tool_name(self) -> &'static str {
        match self {
            Self::Subagent => "subagent",
            Self::DynamicWorkflow => "dynamic_workflow",
            Self::DeepResearch => "deep_research",
        }
    }
}

fn allow_once_permission(method: &str, _: &Value) -> Value {
    if method == "session/request_permission" {
        return json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } });
    }
    json!({})
}

fn build_cascade_server(kind: CascadeKind, tool_args: Value) -> MockLlmServer {
    let name = kind.tool_name();
    MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: format!("{name}-call"),
                name: name.to_owned(),
                args: tool_args,
            },
            MockTurnReply::Hold,
            MockTurnReply::ToolCall {
                call_id: format!("{name}-followup"),
                name: "bash".to_owned(),
                args: json!({
                    "command": "echo cascade-followup",
                    "disposition": "background",
                    "description": "cascade followup"
                }),
            },
            MockTurnReply::Text {
                text: "followup turn completed".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    )
}

async fn wait_for_background_completion(log_path: &Path) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let log = fs::read_to_string(log_path).unwrap_or_default();
        if log
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .any(|event| {
                event["kind"] == "task_lifecycle"
                    && event["disposition"] == "background"
                    && event["phase"] == "completed"
                    && event["exit_code"] == 0
            })
        {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "background bash did not complete after cancellation: {log}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn assert_interrupted_runs(kind: CascadeKind, fixture: &TestFixture, session_db_path: &Path) {
    match kind {
        CascadeKind::Subagent => {
            let states = query_strings(session_db_path, "SELECT state FROM child_run").await;
            assert!(
                !states.is_empty() && states.iter().all(|state| state == "interrupted"),
                "subagent child rows are interrupted without running rows: {states:?}"
            );
        }
        CascadeKind::DynamicWorkflow => {
            let workflow_states =
                query_strings(session_db_path, "SELECT state FROM dynamic_workflow_run").await;
            assert!(
                !workflow_states.is_empty()
                    && workflow_states.iter().all(|state| state == "interrupted"),
                "dynamic_workflow rows are interrupted without running rows: {workflow_states:?}"
            );
            let child_states = query_strings(session_db_path, "SELECT state FROM child_run").await;
            assert!(
                !child_states.is_empty() && child_states.iter().all(|state| state == "interrupted"),
                "dynamic_workflow child rows are interrupted without running rows: {child_states:?}"
            );
        }
        CascadeKind::DeepResearch => {
            let deep_research_dir = fixture.deep_research_dir();
            let databases: Vec<_> = fs::read_dir(&deep_research_dir)
                .unwrap()
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.extension().is_some_and(|extension| extension == "db"))
                .collect();
            assert_eq!(databases.len(), 1, "deep_research databases: {databases:?}");
            let states = query_strings(&databases[0], "SELECT state FROM deep_research_run").await;
            assert!(
                !states.is_empty() && states.iter().all(|state| state == "interrupted"),
                "deep_research rows are interrupted without running rows: {states:?}"
            );
        }
    }
}

async fn run_cancelled_turn(
    client: &mut AcpClient,
    server: &MockLlmServer,
    session_id: &str,
    kind: CascadeKind,
) {
    let name = kind.tool_name();
    let prompt_id = client
        .begin_call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": format!("start {name} cascade fixture") }]
            }),
        )
        .await;
    server
        .wait_for_requests_async(2, Duration::from_secs(5))
        .await;
    let started = tokio::time::Instant::now();
    client
        .notify("session/cancel", json!({ "sessionId": session_id }))
        .await;
    let prompt_resp = client
        .wait_response(prompt_id, Duration::from_secs(5), allow_once_permission)
        .await;
    assert_eq!(prompt_resp["result"]["stopReason"], "cancelled");
    assert!(started.elapsed() < Duration::from_secs(2));
}

async fn run_followup_and_close(client: &mut AcpClient, fixture: &TestFixture, session_id: &str) {
    let followup_id = client
        .begin_call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "run the followup background command" }]
            }),
        )
        .await;
    let followup_resp = client
        .wait_response(followup_id, Duration::from_secs(15), allow_once_permission)
        .await;
    assert_eq!(followup_resp["result"]["stopReason"], "end_turn");
    wait_for_background_completion(&fixture.session_dir(session_id).join("debug.jsonl")).await;
    client.close_session(session_id).await;
    client.close_stdin();
    let status = tokio::time::timeout(Duration::from_secs(10), client.child.wait())
        .await
        .expect("ACP did not exit after EOF")
        .unwrap();
    assert!(status.success(), "ACP exit: {status}");
}

async fn run_cascade_cancel_fixture(kind: CascadeKind, tool_args: Value) {
    let fixture = TestFixture::new(&format!("cascade-{}", kind.tool_name()));
    fixture.suppress_official_extensions();
    let server = build_cascade_server(kind, tool_args);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_scoped_async("approval.mode", "yolo", WriteScope::Project)
        .await;

    let mut client = fixture.spawn_acp().await;
    let init = client.initialize_v1().await;
    assert_eq!(init["result"]["protocolVersion"], 1);
    let session_id = client.new_session(&fixture.root).await;

    run_cancelled_turn(&mut client, &server, &session_id, kind).await;

    let session_db_path = fixture.sessions_dir().join(format!("{session_id}.db"));
    if !cfg!(windows) {
        assert_interrupted_runs(kind, &fixture, &session_db_path).await;
    }

    run_followup_and_close(&mut client, &fixture, &session_id).await;
    assert_interrupted_runs(kind, &fixture, &session_db_path).await;
    let states = query_strings(
        &session_db_path,
        "SELECT state FROM background_task WHERE command LIKE '%cascade-followup%'",
    )
    .await;
    assert_eq!(states, vec!["completed".to_owned()]);
}

#[tokio::test]
async fn acp_cascade_cancel_subagent() {
    run_cascade_cancel_fixture(
        CascadeKind::Subagent,
        json!({
            "agent": "explore",
            "task": "hold subagent child open",
            "description": "cascade subagent"
        }),
    )
    .await;
}

#[tokio::test]
async fn acp_cascade_cancel_dynamic_workflow() {
    run_cascade_cancel_fixture(
        CascadeKind::DynamicWorkflow,
        json!({
            "name": "cascade-flow",
            "script": "local r = agent{agent = 'explore', prompt = 'hold dynamic_workflow child open', label = 'dynamic_workflow child'}; return { summary = r }"
        }),
    )
    .await;
}

#[tokio::test]
async fn acp_cascade_cancel_deep_research() {
    run_cascade_cancel_fixture(
        CascadeKind::DeepResearch,
        json!({
            "action": "run",
            "question": "hold deep_research provider open",
            "depth": "quick",
            "search_tools": [],
            "fetch_tools": []
        }),
    )
    .await;
}
