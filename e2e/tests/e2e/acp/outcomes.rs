use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::{MockWebBackendServer, TestFixture, WebReply};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::{Value, json};

use super::acp_initialize;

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

fn shown_running_output(update: &Value) -> Option<String> {
    let text = match update["sessionUpdate"].as_str()? {
        "terminal_update" => {
            let encoded = update["output"]["data"].as_str()?;
            let bytes = STANDARD.decode(encoded).expect(encoded);
            String::from_utf8(bytes).expect(encoded)
        }
        "tool_call_update" if update["status"].is_null() => {
            update["content"][0]["content"]["text"].as_str()?.to_owned()
        }
        _ => return None,
    };
    Some(text)
}

async fn a_running_command_is_named_and_shows_its_output_once(version: u64) {
    const COMMAND: &str = "echo first; sleep 1; echo second; sleep 1; echo third";
    let server = MockLlmServer::start_texts(vec![
        bash("steps", json!({ "command": COMMAND })),
        text("done"),
    ]);
    let fixture = fixture_with(&format!("acp-running-v{version}"), &server).await;
    let mut client = fixture.spawn_acp().await;
    acp_initialize(&mut client, version).await;
    let session_id = client.new_session(&fixture.root).await;
    client
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "run it" }] }),
            |_, _| json!({}),
        )
        .await;
    if version == 2 {
        client.wait_v2_turn_end().await;
    }
    let updates: Vec<&Value> = client
        .notifications
        .iter()
        .map(|message| &message["params"]["update"])
        .collect();
    let started = updates
        .iter()
        .find(|update| update["toolCallId"] == "steps")
        .unwrap_or_else(|| panic!("no tool call in {updates:?}"));
    assert_eq!(started["title"], format!("bash {COMMAND}"), "{started}");
    assert_eq!(started["name"], "bash", "{started}");
    assert_eq!(
        started["rawInput"],
        json!({ "command": COMMAND }),
        "{started}"
    );
    if version == 2 {
        assert!(
            updates.iter().any(|update| update["command"] == COMMAND),
            "{updates:?}"
        );
    }
    assert!(
        !updates
            .iter()
            .any(|update| update["sessionUpdate"] == "tool_call_content_chunk"),
        "a chunk is added to the output shown before: {updates:?}"
    );
    let shown: Vec<String> = updates
        .iter()
        .filter_map(|update| shown_running_output(update))
        .collect();
    assert!(
        shown.len() >= 2 && shown.iter().all(|text| text.matches("first").count() == 1),
        "{shown:?} {updates:?}"
    );
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn a_running_command_is_named_and_shows_its_output_once_v1() {
    a_running_command_is_named_and_shows_its_output_once(1).await;
}

#[tokio::test]
async fn a_running_command_is_named_and_shows_its_output_once_v2() {
    a_running_command_is_named_and_shows_its_output_once(2).await;
}
