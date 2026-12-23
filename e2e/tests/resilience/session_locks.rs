use std::time::Duration;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

#[tokio::test]
async fn concurrent_open_of_same_session_by_second_process_is_rejected_by_ownership_lock() {
    let fixture = TestFixture::new("session-ownership-lock");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "owner seed".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut owner = fixture.spawn_acp().await;
    owner.initialize_v1().await;
    let session_id = owner.new_session(&fixture.root).await;
    let seeded = owner
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "hold session open" }] }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(seeded["result"]["stopReason"], "end_turn");

    let contender = fixture.run_exec_raw(
        &["--json", "--session", &session_id, "steal session"],
        None,
        &[],
    );
    assert_ne!(contender.status.code(), Some(0));
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&contender.stdout),
        String::from_utf8_lossy(&contender.stderr)
    );
    assert!(
        combined.contains("locked by another lh process"),
        "expected session ownership lock rejection: {combined}"
    );

    owner.close_session(&session_id).await;
    owner.close_stdin();
    let _ = tokio::time::timeout(Duration::from_secs(5), owner.child.wait()).await;

    let server_after = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "reopened after release".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server_after.base_url());
    let after = fixture.run_exec(&["--json", "--session", &session_id, "take over cleanly"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&after.stdout).unwrap()["final_text"],
        "reopened after release"
    );
}
