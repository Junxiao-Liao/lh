use std::time::Duration;

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::json;

#[tokio::test]
async fn parent_cancel_does_not_kill_background_subagent() {
    let fixture = TestFixture::new("subagent-interrupt-isolation");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "bg-sub-1".to_owned(),
                name: "subagent".to_owned(),
                args: json!({
                    "action": "spawn",
                    "agent": "explore",
                    "task": "run in background",
                    "description": "background explore",
                    "background": true
                }),
            },
            MockTurnReply::Hold,
            MockTurnReply::Hold,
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
    let prompt_id = client
        .begin_call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "spawn bg child" }] }),
        )
        .await;
    server
        .wait_for_requests_async(3, Duration::from_secs(8))
        .await;
    client
        .notify("session/cancel", json!({ "sessionId": session_id }))
        .await;
    let cancelled = client
        .wait_response(prompt_id, Duration::from_secs(5), |_, _| json!({}))
        .await;
    assert_eq!(cancelled["result"]["stopReason"], "cancelled");

    let session_db = fixture.sessions_dir().join(format!("{session_id}.db"));
    let states = query_strings(
        &session_db,
        "SELECT disposition || '|' || state FROM child_run",
    )
    .await;
    assert_eq!(states.len(), 1, "child states: {states:?}");
    assert!(
        states[0].starts_with("background|"),
        "expected background child: {states:?}"
    );
    assert!(
        !states[0].ends_with("|interrupted"),
        "parent cancel killed background subagent: {states:?}"
    );
    server.release_holds();
    client.close_session(&session_id).await;
    let _ = client.child.kill().await;
}
