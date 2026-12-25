use std::{path::PathBuf, time::Duration};

use lh_core::api::config::WriteScope;
use lh_e2e::{
    fixtures::{TestFixture, query_strings},
    mock_llm::{MockLlmServer, MockTurnReply, tool_output},
};
use serde_json::json;

fn research_databases(fixture: &TestFixture) -> Vec<PathBuf> {
    std::fs::read_dir(fixture.deep_research_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "db"))
        .collect()
}

fn prune(fixture: &TestFixture) -> String {
    let output = fixture.run_lh(&["storage", "prune"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[tokio::test]
async fn a_running_deep_research_run_survives_a_prune_of_a_project_over_its_size_limit() {
    let fixture = TestFixture::new("retention-research");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "start-research".to_owned(),
                name: "deep_research".to_owned(),
                args: json!({
                    "action": "run",
                    "question": "hold the planner open",
                    "depth": "quick",
                    "search_tools": [],
                    "fetch_tools": []
                }),
            },
            MockTurnReply::Hold,
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    for (key, value) in [
        ("approval.mode", "yolo"),
        ("storage.max_project_bytes", "1"),
    ] {
        fixture
            .configure_scoped_async(key, value, WriteScope::Project)
            .await;
    }

    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    client
        .begin_call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "research something long" }]
            }),
        )
        .await;
    server
        .wait_for_requests_async(2, Duration::from_secs(20))
        .await;
    let running = research_databases(&fixture);
    assert_eq!(running.len(), 1, "{running:?}");

    let report = prune(&fixture);
    assert!(report.contains("0 deep research runs"), "{report}");
    assert_eq!(research_databases(&fixture), running);
    let run_id = running[0].file_stem().unwrap().to_str().unwrap().to_owned();
    assert_eq!(
        query_strings(&running[0], "SELECT state FROM deep_research_run").await,
        ["running"]
    );

    let second = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "resume-research".to_owned(),
                name: "deep_research".to_owned(),
                args: json!({ "action": "resume", "resume": run_id }),
            },
            MockTurnReply::Text {
                text: "could not resume".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&second.base_url());
    fixture.run_exec(&["--json", "--allow-mutations", "resume that research"]);
    let refusal = tool_output(&second, "resume-research");
    assert!(
        refusal.contains(&format!("deep research run {run_id} is still running")),
        "{refusal}"
    );

    let _ = client.child.kill().await;
    let _ = client.child.wait().await;
    let report = prune(&fixture);
    assert!(report.contains("1 deep research runs"), "{report}");
    assert!(research_databases(&fixture).is_empty());
}
