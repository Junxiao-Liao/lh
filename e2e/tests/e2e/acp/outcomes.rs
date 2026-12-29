use std::time::Duration;

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::{MockWebBackendServer, TestFixture, WebReply};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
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

#[tokio::test]
async fn a_subtask_that_failed_is_not_called_completed() {
    let server = MockLlmServer::start_texts(vec![MockTurnReply::Status {
        status: 400,
        content_type: "application/json",
        body: json!({ "error": { "message": "the model refused the task" } }).to_string(),
    }]);
    let fixture = fixture_with("acp-subtask-failed", &server).await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    let response = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "/subtask general count the files" }],
            }),
            |_, _| json!({}),
        )
        .await;
    let shown = json!(client.notifications).to_string();
    assert!(
        shown.contains("subagent general failed: ") && shown.contains("the model refused the task"),
        "{response} {shown}"
    );

    let refused = client
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "/subtask" }] }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(
        refused["error"]["message"], refused["error"]["data"],
        "{refused}"
    );
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn a_pause_of_the_provider_is_told_and_ends_with_a_cancel() {
    let server = MockWebBackendServer::start(|_| {
        WebReply::json(429, &json!({ "error": { "message": "slow down" } }))
            .with_header("retry-after", "300")
    });
    let fixture = TestFixture::new("acp-provider-pause");
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v2().await;
    let session = client.new_session(&fixture.root).await;
    client
        .call(
            "session/prompt",
            json!({ "sessionId": session, "prompt": [{ "type": "text", "text": "question" }] }),
            |_, _| json!({}),
        )
        .await;
    client
        .collect_notifications(Duration::from_millis(1500))
        .await;
    let shown = json!(client.notifications).to_string();
    assert!(shown.contains("slow down; next try in 5m "), "{shown}");
    client
        .notify("session/cancel", json!({ "sessionId": session }))
        .await;
    client
        .wait_for_update(
            |update| update["params"]["update"]["stopReason"] == "cancelled",
            |_, _| json!({}),
        )
        .await;
    let _ = client.child.kill().await;
}

fn bash(call_id: &str, args: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "bash".to_owned(),
        args,
    }
}

#[tokio::test]
async fn a_command_without_a_time_limit_is_stopped_and_keeps_its_output() {
    let server = MockLlmServer::start_texts(vec![
        bash("endless", json!({ "command": "echo early; sleep 60" })),
        bash(
            "limited",
            json!({ "command": "sleep 2; echo late", "timeout": 30 }),
        ),
        text("done"),
    ]);
    let fixture = fixture_with("acp-stopped-command", &server).await;
    fixture
        .configure_scoped_async("bash.foreground.stop_seconds", "1", WriteScope::Project)
        .await;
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
    let stopped = tool_output(&server, "endless");
    for part in [
        "early",
        "timed out after 1s",
        "to run longer, set timeout or use background",
    ] {
        assert!(stopped.contains(part), "{stopped}");
    }
    let finished = tool_output(&server, "limited");
    assert!(
        finished.contains("late") && !finished.contains("timed out"),
        "{finished}"
    );
    let _ = client.child.kill().await;
}
