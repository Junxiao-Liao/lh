use lh_e2e::fixtures::{TestFixture, execute_statements};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::json;

use super::{config_options_json, find_config_option, select_values, update_config_options_json};

#[tokio::test]
async fn acp_advertised_models_round_trip_and_current_model_set_is_idempotent() {
    let fixture = TestFixture::new("model-round-trip");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut v2 = fixture.spawn_acp().await;
    v2.initialize_v2().await;
    let created = v2
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let options = config_options_json(&created);
    let mut values = select_values(find_config_option(&options, "model").unwrap());
    values.sort();
    values.dedup();
    assert!(values.contains(&"mock/m1".to_owned()) && values.contains(&"mock/m2".to_owned()));
    assert!(!values.iter().any(|v| v == "default"));
    for value in &values {
        assert!(
            v2.call(
                "session/set_config_option",
                json!({ "sessionId": session_id, "configId": "model", "type": "id", "value": value }),
                |_, _| json!({}),
            )
            .await
            .get("error")
            .is_none()
        );
    }
    let current = values.last().unwrap().clone();
    assert!(
        v2.call(
            "session/set_config_option",
            json!({ "sessionId": session_id, "configId": "model", "type": "id", "value": current }),
            |_, _| json!({}),
        )
        .await
        .get("error")
        .is_none()
    );
    let _ = v2.child.kill().await;
    let _ = v2.child.wait().await;

    let mut v1 = fixture.spawn_acp().await;
    v1.initialize_v1().await;
    let session_id = v1.new_session(&fixture.root).await;
    for value in &values {
        assert!(
            v1.call(
                "session/set_model",
                json!({ "sessionId": session_id, "modelId": value }),
                |_, _| json!({})
            )
            .await
            .get("error")
            .is_none()
        );
    }
    let _ = v1.child.kill().await;
}

#[tokio::test]
async fn acp_model_selection_survives_close_resume_and_load() {
    let fixture = TestFixture::new("model-persistence");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    client.initialize_v2().await;
    let session_id = client.new_session(&fixture.root).await;
    assert!(
        client
            .call(
                "session/set_config_option",
                json!({ "sessionId": session_id, "configId": "model", "type": "id", "value": "mock/m2" }),
                |_, _| json!({}),
            )
            .await
            .get("error")
            .is_none()
    );
    client.close_session(&session_id).await;
    let _ = client.child.kill().await;
    let _ = client.child.wait().await;

    let mut resumed = fixture.spawn_acp().await;
    resumed.initialize_v2().await;
    let resumed_resp = resumed
        .call(
            "session/resume",
            json!({ "sessionId": session_id, "cwd": fixture.root }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(
        find_config_option(&config_options_json(&resumed_resp), "model").unwrap()["currentValue"],
        "mock/m2"
    );
    resumed.close_session(&session_id).await;
    let _ = resumed.child.kill().await;
    let _ = resumed.child.wait().await;

    let mut loaded = fixture.spawn_acp().await;
    loaded.initialize_v1().await;
    let loaded_resp = loaded
        .call(
            "session/load",
            json!({ "sessionId": session_id, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(
        find_config_option(&config_options_json(&loaded_resp), "model").unwrap()["currentValue"],
        "mock/m2"
    );
    let _ = loaded.child.kill().await;
}

#[tokio::test]
async fn acp_invalid_default_model_returns_invalid_params_with_detail() {
    let fixture = TestFixture::new("invalid-default-model");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    client.initialize_v2().await;
    let session_id = client.new_session(&fixture.root).await;
    let response = client
        .call(
            "session/set_config_option",
            json!({ "sessionId": session_id, "configId": "model", "type": "id", "value": "default" }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(response["error"]["code"], -32602);
    let detail = response["error"]["data"].as_str().unwrap_or("");
    assert!(detail.contains("invalid model") && detail.contains("default"));
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_v2_advertises_cached_catalog_models() {
    let fixture = TestFixture::new("cached-catalog");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/cached-deep").await;
    execute_statements(
        &fixture.global_config_db(),
        &[
            "INSERT OR REPLACE INTO model_catalog (provider_id, fetched_at_ms, source_url) VALUES ('mock', 1, 'mock-cache')",
            "INSERT OR REPLACE INTO model_entry (provider_id, model_id, display_name, context_window, output_limit, thinking_style, input_image, format) VALUES ('mock', 'cached-deep', 'Cached Deep', 128000, 8192, 'effort', 0, NULL)",
            "INSERT OR REPLACE INTO model_thinking_level (provider_id, model_id, position, level) VALUES ('mock', 'cached-deep', 0, 'low')",
            "INSERT OR REPLACE INTO model_thinking_level (provider_id, model_id, position, level) VALUES ('mock', 'cached-deep', 1, 'high')",
        ],
    )
    .await;

    let mut client = fixture.spawn_acp().await;
    client.initialize_v2().await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let options = config_options_json(&created);
    let model = find_config_option(&options, "model").unwrap();
    assert_eq!(model["currentValue"], "mock/cached-deep");
    let values = select_values(model);
    assert!(values.contains(&"mock/m1".to_owned()) && values.contains(&"mock/m2".to_owned()));
    assert_eq!(
        values
            .iter()
            .filter(|v| v.as_str() == "mock/cached-deep")
            .count(),
        1
    );
    assert_eq!(
        select_values(find_config_option(&options, "thought_level").unwrap()),
        vec!["off", "low", "high"]
    );
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_v1_unconfigured_model_config_and_legacy_set_model_reach_provider() {
    let fixture = TestFixture::new("unconfigured-v1");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "first".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "second".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());

    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    assert!(
        client
            .call(
                "session/set_config_option",
                json!({ "sessionId": session_id, "configId": "model", "value": "mock/m1" }),
                |_, _| json!({})
            )
            .await
            .get("error")
            .is_none()
    );
    let first = client
        .call("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "first turn" }] }), |_, _| json!({}))
        .await;
    assert_eq!(first["result"]["stopReason"], "end_turn");
    assert!(
        client
            .call(
                "session/set_model",
                json!({ "sessionId": session_id, "modelId": "mock/m2" }),
                |_, _| json!({})
            )
            .await
            .get("error")
            .is_none()
    );
    let second = client
        .call("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "second turn" }] }), |_, _| json!({}))
        .await;
    assert_eq!(second["result"]["stopReason"], "end_turn");
    assert_eq!(server.recorded_requests().len(), 2);
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_v2_cross_provider_model_switch_routes_next_turn() {
    let fixture = TestFixture::new("cross-provider");
    fixture.suppress_official_extensions();
    let server_a = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "provider a".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    let server_b = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "provider b".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    let models = "[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\nthinking_levels = [\"low\", \"medium\", \"high\"]\n";
    fixture.install_provider("mockprov-a", "mocka", &server_a.base_url(), models, None);
    fixture.install_provider("mockprov-b", "mockb", &server_b.base_url(), models, None);
    fixture.configure_model("mocka/m1").await;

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
    let options = config_options_json(&created);
    let groups: Vec<String> = find_config_option(&options, "model").unwrap()["options"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|group| group["groupId"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(groups, vec!["mocka", "mockb"]);

    client.call("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "use provider a" }] }), |_, _| json!({})).await;
    client.wait_v2_turn_end().await;
    assert_eq!(
        (
            server_a.recorded_requests().len(),
            server_b.recorded_requests().len()
        ),
        (1, 0)
    );

    let switched = client
        .call("session/set_config_option", json!({ "sessionId": session_id, "configId": "model", "type": "id", "value": "mockb/m1" }), |_, _| json!({}))
        .await;
    assert_eq!(
        find_config_option(&config_options_json(&switched), "model").unwrap()["currentValue"],
        "mockb/m1"
    );
    client.call("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "use provider b" }] }), |_, _| json!({})).await;
    client.wait_v2_turn_end().await;
    assert_eq!(
        (
            server_a.recorded_requests().len(),
            server_b.recorded_requests().len()
        ),
        (1, 1)
    );
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_v2_model_switch_dynamically_updates_thought_levels() {
    let fixture = TestFixture::new("dynamic-thought");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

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
    assert_eq!(
        select_values(find_config_option(&config_options_json(&created), "thought_level").unwrap()),
        vec!["off", "low", "medium", "high"]
    );

    let non_reasoning = client
        .call("session/set_config_option", json!({ "sessionId": session_id, "configId": "model", "type": "id", "value": "mock/m2" }), |_, _| json!({}))
        .await;
    let update = client
        .wait_for_update(
            |u| u["params"]["update"]["sessionUpdate"] == "config_option_update",
            |_, _| json!({}),
        )
        .await;
    assert!(find_config_option(&update_config_options_json(&update), "thought_level").is_none());
    assert!(find_config_option(&config_options_json(&non_reasoning), "thought_level").is_none());

    let reasoning = client
        .call("session/set_config_option", json!({ "sessionId": session_id, "configId": "model", "type": "id", "value": "mock/m1" }), |_, _| json!({}))
        .await;
    let update = client
        .wait_for_update(
            |u| u["params"]["update"]["sessionUpdate"] == "config_option_update",
            |_, _| json!({}),
        )
        .await;
    assert_eq!(
        select_values(
            find_config_option(&update_config_options_json(&update), "thought_level").unwrap()
        ),
        vec!["off", "low", "medium", "high"]
    );
    assert_eq!(
        select_values(
            find_config_option(&config_options_json(&reasoning), "thought_level").unwrap()
        ),
        vec!["off", "low", "medium", "high"]
    );
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_v2_stale_catalog_refresh_pushes_updated_model_options() {
    let fixture = TestFixture::new("catalog-refresh");
    fixture.suppress_official_extensions();
    let catalog_body = json!({
        "data": [{ "id": "live-reasoner", "name": "Live Reasoner", "supported_parameters": ["reasoning"], "context_length": 128000 }]
    });
    let server = MockLlmServer::start_with_catalog(Vec::new(), "ALLOW", Some(catalog_body));
    fixture.install_provider(
        "mockcat",
        "mock",
        &server.base_url(),
        "[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n",
        Some("/catalog"),
    );
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    client.initialize_v2().await;
    let session_id = client.new_session(&fixture.root).await;
    let update = client
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "config_option_update"
                    && update_config_options_json(u)
                        .iter()
                        .find(|opt| opt["configId"] == "model")
                        .is_some_and(|model| {
                            select_values(model).contains(&"mock/live-reasoner".to_owned())
                        })
            },
            |_, _| json!({}),
        )
        .await;
    assert!(
        select_values(find_config_option(&update_config_options_json(&update), "model").unwrap())
            .contains(&"mock/live-reasoner".to_owned())
    );
    let switched = client
        .call("session/set_config_option", json!({ "sessionId": session_id, "configId": "model", "type": "id", "value": "mock/live-reasoner" }), |_, _| json!({}))
        .await;
    assert_eq!(
        select_values(
            find_config_option(&config_options_json(&switched), "thought_level").unwrap()
        ),
        vec!["off", "low", "medium", "high"]
    );
    let _ = client.child.kill().await;
}
