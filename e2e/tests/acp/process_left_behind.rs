use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

fn run_command(call_id: &str, command: &str) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "bash".to_owned(),
        args: json!({ "command": command }),
    }
}

#[tokio::test]
async fn a_finished_command_is_not_updated_by_a_process_that_it_left_behind() {
    let fixture = TestFixture::new("acp-left-behind");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            run_command(
                "leaves-a-writer",
                "echo ready; (while [ ! -e stop ]; do echo log; sleep 0.3; done) &",
            ),
            run_command("later-command", "sleep 1; touch stop"),
            MockTurnReply::Text {
                text: "done".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    client
        .call(
            "session/prompt",
            json!({
                "sessionId": created["result"]["sessionId"],
                "prompt": [{ "type": "text", "text": "start a server" }]
            }),
            |_, _| json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } }),
        )
        .await;
    let updates: Vec<&Value> = client
        .notifications
        .iter()
        .map(|message| &message["params"]["update"])
        .filter(|update| update["toolCallId"] == "leaves-a-writer")
        .collect();
    assert_eq!(
        updates.last().map(|update| &update["status"]),
        Some(&json!("completed")),
        "{updates:?}"
    );
    let _ = client.child.kill().await;
}
