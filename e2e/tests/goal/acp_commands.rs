use lh_e2e::mock_llm::MockLlmServer;
use lh_e2e::{acp_client::AcpClient, fixtures::TestFixture};
use serde_json::{Value, json};

use super::{fixture_with, text, update_goal};

async fn prompt(client: &mut AcpClient, version: u64, session: &str, prompt: &str) -> Value {
    let response = client
        .call(
            "session/prompt",
            json!({ "sessionId": session, "prompt": [{ "type": "text", "text": prompt }] }),
            |_, _| json!({}),
        )
        .await;
    if version == 2 {
        client.wait_v2_turn_end().await;
    }
    response
}

async fn run_goal_over_acp(fixture: &TestFixture, server: &MockLlmServer, version: u64) {
    let mut client = fixture.spawn_acp().await;
    if version == 1 {
        client.initialize_v1().await;
    } else {
        client.initialize_v2().await;
    }
    let session = client.new_session(&fixture.root).await;
    if version == 1 {
        let commands = client
            .wait_for_update(
                |update| update["params"]["update"]["sessionUpdate"] == "available_commands_update",
                |_, _| json!({}),
            )
            .await;
        assert!(commands.to_string().contains("\"goal\""), "{commands}");
    }
    let response = prompt(&mut client, version, &session, "/goal reach it").await;
    assert!(response.get("error").is_none(), "{response}");
    prompt(&mut client, version, &session, "/goal status").await;
    let shown = json!(client.notifications).to_string();
    assert!(
        shown.contains("Goal completed · turn 2/64") && shown.contains("Last note: it is reached"),
        "v{version}: {shown}"
    );
    assert_eq!(shown.contains("\"Goal completed\""), version == 2);
    assert_eq!(server.request_count(), 3);
    let _ = client.child.kill().await;
}

#[test]
fn a_goal_runs_within_one_prompt_of_an_acp_client() {
    for version in [1, 2] {
        let server = MockLlmServer::start_texts(vec![
            text("STEP"),
            update_goal("completed", "it is reached"),
            text("REACHED"),
        ]);
        let fixture = fixture_with(&format!("goal-acp-v{version}"), &server);
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(run_goal_over_acp(&fixture, &server, version));
    }
}
