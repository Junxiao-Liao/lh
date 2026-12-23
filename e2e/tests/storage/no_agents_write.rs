use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::wait_for;
use serde_json::{Value, json};

#[tokio::test]
async fn fresh_repo_never_creates_dot_agents_across_exec_acp_and_tui() {
    let fixture = TestFixture::new("zero-agents-write");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "exec clean".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "acp clean".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.configured_mock_server(&server.base_url());
    assert!(!fixture.root.join(".agents").exists());

    let exec_out = fixture.run_exec(&["--json", "stay clean in exec"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&exec_out.stdout).unwrap()["final_text"],
        "exec clean"
    );
    assert!(
        !fixture.root.join(".agents").exists(),
        "lh exec created .agents/"
    );

    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    let acp_resp = client
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "stay clean in acp" }] }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(acp_resp["result"]["stopReason"], "end_turn");
    client.close_session(&session_id).await;
    let _ = client.child.kill().await;
    assert!(
        !fixture.root.join(".agents").exists(),
        "lh acp created .agents/"
    );

    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    drop(pty);
    assert!(
        !fixture.root.join(".agents").exists(),
        "lh tui created .agents/"
    );
    assert!(fixture.project_config_db().is_file());
    assert!(fixture.global_config_db().is_file());
}
