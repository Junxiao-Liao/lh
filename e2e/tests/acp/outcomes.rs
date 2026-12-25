use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

fn text(reply: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: reply.to_owned(),
        delay_ms: 0,
    }
}

async fn fixture_with(tag: &str, server: &MockLlmServer) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_scoped_async("approval.mode", "yolo", WriteScope::Project)
        .await;
    fixture
}

#[tokio::test]
async fn a_command_that_exits_with_an_error_is_a_failed_tool_call() {
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "fails".to_owned(),
            name: "bash".to_owned(),
            args: json!({ "command": "echo reason; exit 3" }),
        },
        text("saw it"),
    ]);
    let fixture = fixture_with("acp-exit-code", &server).await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v2().await;
    let session_id = client.new_session(&fixture.root).await;
    client
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "run it" }] }),
            |_, _| json!({}),
        )
        .await;
    client.wait_v2_turn_end().await;
    let updates: Vec<&Value> = client
        .notifications
        .iter()
        .map(|message| &message["params"]["update"])
        .collect();
    assert!(
        updates
            .iter()
            .any(|update| update["toolCallId"] == "fails" && update["status"] == "failed"),
        "{updates:?}"
    );
    assert!(
        updates
            .iter()
            .any(|update| update["exitStatus"]["exitCode"] == 3),
        "{updates:?}"
    );
    let _ = client.child.kill().await;
}
