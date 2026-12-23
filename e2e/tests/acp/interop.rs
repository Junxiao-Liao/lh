use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::json;

use super::{config_options_json, find_config_option};

#[tokio::test]
async fn acp_openrouter_style_model_ref_and_effort_off_stay_session_scoped_and_surface_errors() {
    let fixture = TestFixture::new("acp-openrouter-interop");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "openrouter style ok".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Status {
                status: 400,
                content_type: "application/json",
                body: "{\"error\":{\"message\":\"EXACT_UPSTREAM_400_DETAIL\"}}".to_owned(),
            },
        ],
        "ALLOW",
    );
    let models = "[[provider.models]]\nid = \"vendor/model:free\"\ncontext_window = 65536\ninput_image = false\nthinking_levels = [\"low\", \"high\"]\nthinking_style = \"effort\"\n";
    fixture.install_provider("mockor", "openrouter", &server.base_url(), models, None);
    fixture
        .configure_model("openrouter/vendor/model:free")
        .await;
    fixture.configure_key_async("thinking", "0.9").await;

    let mut client = fixture.spawn_acp().await;
    client.initialize_v2().await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let effort = client
        .call(
            "session/set_config_option",
            json!({ "sessionId": session_id, "configId": "thought_level", "type": "id", "value": "off" }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(
        find_config_option(&config_options_json(&effort), "thought_level").unwrap()["currentValue"],
        "off"
    );
    assert_eq!(
        fixture.project_config_value("thinking").as_deref(),
        Some("0.9"),
        "session-scoped thought_level must not overwrite project config.db"
    );

    client
        .call("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "free model turn" }] }), |_, _| json!({}))
        .await;
    client.wait_v2_turn_end().await;
    let req = &server.captured_json_requests()[0];
    assert_eq!(req["model"], "vendor/model:free");

    let fail_id = client
        .send_request("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "trigger upstream 400" }] }))
        .await;
    client.wait_for_id(fail_id, &mut |_, _| json!({})).await;
    let _ = client
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "state_update"
                    && u["params"]["update"]["state"] == "idle"
            },
            |_, _| json!({}),
        )
        .await;
    let all_updates = serde_json::to_string(&client.notifications).unwrap();
    assert!(
        all_updates.contains("EXACT_UPSTREAM_400_DETAIL") || all_updates.contains("400"),
        "upstream error detail missing from ACP notifications: {all_updates}"
    );
    let _ = client.child.kill().await;
}
