use lh_e2e::failure_details::ShownCommand;
use std::fs;

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::{TestFixture, query_count};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

#[test]
fn separate_workspaces_isolate_project_state_under_projects_key() {
    let fixture_a = TestFixture::new("iso-ws-a");
    fixture_a.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "workspace a done".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "workspace b done".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture_a.install_mock_provider(&server.base_url());
    fixture_a.configure_model_blocking("mock/m1");

    let ws_b = fixture_a.base.join("project-b");
    fs::create_dir_all(&ws_b).unwrap();
    fs::write(ws_b.join("AGENTS.md"), "# project b\n").unwrap();
    let paths_a = fixture_a.project_paths();
    let paths_b = fixture_a.project_paths_for(&ws_b);
    assert_ne!(paths_a.workspace_key(), paths_b.workspace_key());

    let run_a = fixture_a.run_exec(&["--json", "hello from a"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&run_a.stdout).unwrap()["final_text"],
        "workspace a done"
    );
    let mut cmd_b = fixture_a.command(&["exec", "--json", "--model", "mock/m1", "hello from b"]);
    cmd_b.current_dir(&ws_b);
    let run_b = cmd_b.shown_output().unwrap();
    assert_eq!(
        run_b.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&run_b.stderr)
    );

    assert!(paths_a.config_database().is_file());
    assert!(paths_a.workspace_metadata_file().is_file());
    assert!(paths_b.workspace_metadata_file().is_file());
    assert!(paths_a.sessions_directory().is_dir());
    assert!(paths_b.sessions_directory().is_dir());
    assert_ne!(paths_a.sessions_directory(), paths_b.sessions_directory());
    assert!(!fixture_a.root.join(".agents").exists());
    assert!(!ws_b.join(".agents").exists());
}

#[tokio::test]
async fn protected_harness_state_writes_require_explicit_approval_without_project_grant() {
    let fixture = TestFixture::new("protected-state-write");
    fixture.suppress_official_extensions();
    let target_auth = fixture.auth_db();
    let target_data = fixture.roots().data_dir().join("tampered.txt");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "tamper-auth".to_owned(),
                name: "write".to_owned(),
                args: json!({ "path": target_auth.to_string_lossy(), "content": "corrupt" }),
            },
            MockTurnReply::ToolCall {
                call_id: "tamper-data".to_owned(),
                name: "edit".to_owned(),
                args: json!({
                    "files": [{
                        "path": target_data.to_string_lossy(),
                        "edits": [{ "old_text": "a", "new_text": "b" }]
                    }]
                }),
            },
            MockTurnReply::Text {
                text: "protected check done".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_scoped_async("approval.mode", "yolo", WriteScope::Project)
        .await;

    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;

    let mut permission_options = Vec::new();
    let response = client
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "try writing protected files" }] }),
            |method, params| {
                if method == "session/request_permission" {
                    let opts: Vec<String> = params["options"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(|o| o["optionId"].as_str().map(str::to_owned))
                        .collect();
                    permission_options.push(opts);
                    return json!({ "outcome": { "outcome": "selected", "optionId": "reject_once" } });
                }
                json!({})
            },
        )
        .await;
    assert_eq!(response["result"]["stopReason"], "end_turn");
    assert!(
        !permission_options.is_empty(),
        "protected write must prompt even in yolo mode"
    );
    for opts in &permission_options {
        assert!(
            !opts.iter().any(|opt| opt == "allow_project"),
            "protected write must not offer allow_project: {opts:?}"
        );
    }
    assert!(!target_data.exists());
    assert_eq!(
        query_count(
            &fixture.project_config_db(),
            "SELECT COUNT(*) FROM project_grant"
        )
        .await,
        0
    );
    let _ = client.child.kill().await;
}
