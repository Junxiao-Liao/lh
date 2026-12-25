use std::{fs, os::unix::fs::symlink, time::Duration};

use lh_e2e::{
    acp_client::AcpClient,
    fixtures::TestFixture,
    mock_llm::{MockLlmServer, MockTurnReply},
};
use serde_json::json;

use super::{acp_initialize, acp_prompt_text};

const STOPS_SLOWLY: &str = "trap 'sleep 1; exit 0' TERM; echo > started; sleep 300 & wait";

#[tokio::test]
async fn a_session_closed_while_it_works_can_be_resumed_at_once() {
    let fixture = TestFixture::new("acp-close-working");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![MockTurnReply::ToolCall {
            call_id: "slow".to_owned(),
            name: "bash".to_owned(),
            args: json!({ "command": STOPS_SLOWLY }),
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture.configure_key_async("approval.mode", "yolo").await;
    let linked_home = fixture.base.join("linked-home");
    symlink(&fixture.home, &linked_home).unwrap();

    let mut client = AcpClient::spawn(&fixture.root, &linked_home).await;
    assert!(acp_initialize(&mut client, 2).await.get("error").is_none());
    let workspace = json!({ "cwd": fixture.root, "mcpServers": [] });
    let created = client
        .call("session/new", workspace, |_, _| json!({}))
        .await;
    let session = created["result"]["sessionId"].as_str().unwrap().to_owned();
    acp_prompt_text(&mut client, &session, "start it").await;
    let started = fixture.root.join("started");
    tokio::time::timeout(Duration::from_secs(20), async {
        while !fs::exists(&started).unwrap() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();

    client.close_session(&session).await;
    let resumed = client
        .call(
            "session/resume",
            json!({ "sessionId": session, "cwd": fixture.root }),
            |_, _| json!({}),
        )
        .await;
    assert!(resumed.get("error").is_none(), "{resumed}");
}
