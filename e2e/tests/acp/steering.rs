use std::time::Duration;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::json;

#[tokio::test]
async fn acp_v1_mid_turn_steer_reaches_next_model_step_without_cancel() {
    let fixture = TestFixture::new("steer-v1");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "first".to_owned(),
                delay_ms: 1200,
            },
            MockTurnReply::Text {
                text: "steered".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    let init = client.initialize_v1().await;
    assert_eq!(
        init["result"]["agentCapabilities"]["_meta"]["acpc/midTurnInput"],
        true
    );
    let session_id = client.new_session(&fixture.root).await;
    let prompt_id = client
        .send_request("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "start slowly" }] }))
        .await;
    server
        .wait_for_requests_async(1, Duration::from_secs(5))
        .await;
    let steered = client
        .call("session/steer", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "mid-turn correction" }] }), |_, _| json!({}))
        .await;
    assert_eq!(steered["result"]["accepted"], true);
    assert_eq!(steered["result"]["mode"], "steered");
    let finished = client.wait_for_id(prompt_id, &mut |_, _| json!({})).await;
    assert_eq!(finished["result"]["stopReason"], "end_turn");
    let requests = server.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].contains("start slowly") && requests[1].contains("mid-turn correction"));
}

#[tokio::test]
async fn acp_v1_mid_turn_steer_after_completion_is_idle_not_queued() {
    let fixture = TestFixture::new("steer-idle-v1");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "first".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "next".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    let first = client
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "start" }] }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(first["result"]["stopReason"], "end_turn");
    let late = client
        .call("session/steer", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "late correction" }] }), |_, _| json!({}))
        .await;
    assert_eq!(late["result"]["accepted"], false);
    assert_eq!(late["result"]["mode"], "idle");
    let next = client
        .call("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "next normal" }] }), |_, _| json!({}))
        .await;
    assert_eq!(next["result"]["stopReason"], "end_turn");
    let requests = server.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].contains("next normal") && !requests[1].contains("late correction"));
}

#[tokio::test]
async fn acp_v2_mid_turn_steer_reaches_next_model_step_without_cancel() {
    let fixture = TestFixture::new("steer-v2");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "first".to_owned(),
                delay_ms: 1200,
            },
            MockTurnReply::Text {
                text: "steered".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    let init = client.initialize_v2().await;
    assert_eq!(
        init["result"]["capabilities"]["_meta"]["acpc/midTurnInput"],
        true
    );
    let session_id = client.new_session(&fixture.root).await;
    let prompt_id = client
        .send_request("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "start slowly" }] }))
        .await;
    client.wait_for_id(prompt_id, &mut |_, _| json!({})).await;
    server
        .wait_for_requests_async(1, Duration::from_secs(5))
        .await;
    let steered = client
        .call("session/steer", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "mid-turn correction" }] }), |_, _| json!({}))
        .await;
    assert_eq!(steered["result"]["accepted"], true);
    assert_eq!(steered["result"]["mode"], "steered");
    client.wait_v2_turn_end().await;
    let requests = server.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].contains("start slowly") && requests[1].contains("mid-turn correction"));
}
