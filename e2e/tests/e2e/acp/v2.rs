use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use lh_e2e::acp_client::AcpClient;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

fn build_v2_baseline_server() -> MockLlmServer {
    MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "ask-no-cap".to_owned(),
                name: "ask".to_owned(),
                args: json!({ "questions": [{ "question": "Missing elicitation?" }] }),
            },
            MockTurnReply::Text {
                text: "First reply.".to_owned(),
                delay_ms: 250,
            },
            MockTurnReply::Text {
                text: "Held reply.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::ToolCall {
                call_id: "w-drop".to_owned(),
                name: "write".to_owned(),
                args: json!({ "path": "dropped.txt", "content": "must not commit\n" }),
            },
            MockTurnReply::Text {
                text: "slow-cancel".to_owned(),
                delay_ms: 3000,
            },
        ],
        "ALLOW",
    )
}

async fn verify_v2_config_and_slash_commands(
    client: &mut AcpClient,
    fixture: &TestFixture,
    session_id: &str,
) -> PathBuf {
    let thought_cfg = client
        .call(
            "session/set_config_option",
            json!({ "sessionId": session_id, "configId": "thought_level", "type": "id", "value": "high" }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        thought_cfg["result"]["configOptions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|opt| opt["configId"] == "thought_level" && opt["currentValue"] == "high")
    );

    for slash in ["/config", "/skills", "/reload"] {
        let id = client
            .send_request(
                "session/prompt",
                json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": slash }] }),
            )
            .await;
        client.wait_for_id(id, &mut |_, _| json!({})).await;
        client.wait_v2_turn_end().await;
    }
    let export_path = fixture.root.join("acp-export.md");
    let export_id = client
        .send_request("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": format!("/export {}", export_path.display()) }] }))
        .await;
    client.wait_for_id(export_id, &mut |_, _| json!({})).await;
    client.wait_v2_turn_end().await;
    assert!(export_path.is_file());

    assert!(
        client
            .call("auth/logout", json!({}), |_, _| json!({}))
            .await
            .get("error")
            .is_none()
    );
    let cfg = client
        .call(
            "session/set_config_option",
            json!({ "sessionId": session_id, "configId": "model", "type": "id", "value": "mock/m2" }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        cfg["result"]["configOptions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|opt| opt["configId"] == "model" && opt["currentValue"] == "mock/m2")
    );
    export_path
}

async fn verify_v2_held_prompts_and_transport_loss(
    client: &mut AcpClient,
    fixture: &TestFixture,
    session_id: &str,
) {
    let mut elicitation_sent = false;
    let first_id = client
        .send_request("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "Prompt one" }] }))
        .await;
    let first_resp = client
        .wait_for_id(first_id, &mut |method, _| {
            if method == "elicitation/create" {
                elicitation_sent = true;
            }
            json!({})
        })
        .await;
    assert!(first_resp["result"]["messageId"].as_str().is_some());
    let second_id = client
        .send_request("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "Prompt two held" }] }))
        .await;
    client.wait_v2_turn_end().await;
    assert!(!elicitation_sent);
    let second_resp = client.wait_for_id(second_id, &mut |_, _| json!({})).await;
    assert!(second_resp["result"]["messageId"].as_str().is_some());
    client.wait_v2_turn_end().await;

    let drop_prompt = client
        .send_request("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "Trigger write then kill transport" }] }))
        .await;
    client.wait_for_id(drop_prompt, &mut |_, _| json!({})).await;
    loop {
        let msg = client.read_message().await;
        if msg.get("method").and_then(Value::as_str) == Some("session/request_permission") {
            let tool_call = &msg["params"]["subject"]["toolCall"];
            assert_eq!(msg["params"]["subject"]["type"].as_str(), Some("tool_call"));
            assert_eq!(tool_call["kind"].as_str(), Some("edit"));
            assert!(tool_call["locations"].as_array().is_some_and(|locs| {
                locs.iter()
                    .filter_map(|l| l["path"].as_str())
                    .any(|p| p.ends_with("dropped.txt") && std::path::Path::new(p).is_absolute())
            }));
            client.close_stdin();
            let _ = client.child.wait().await;
            break;
        }
    }
    assert!(!fixture.root.join("dropped.txt").exists());
}

async fn verify_v2_resume_and_cancel(fixture: &TestFixture, session_id: &str) {
    let mut resumed = fixture.spawn_acp().await;
    resumed.initialize_v2().await;
    let res = resumed
        .call("session/resume", json!({ "sessionId": session_id, "cwd": fixture.root, "replayFrom": { "type": "start" } }), |_, _| json!({}))
        .await;
    assert!(res.get("error").is_none());
    assert!(
        resumed
            .notifications
            .iter()
            .any(|u| u["params"]["update"]["sessionUpdate"] == "replay_complete")
    );
    let cancel_id = resumed
        .send_request(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "Slow work" }] }),
        )
        .await;
    resumed.wait_for_id(cancel_id, &mut |_, _| json!({})).await;
    resumed
        .send_notification("session/cancel", json!({ "sessionId": session_id }))
        .await;
    resumed
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "state_update"
                    && u["params"]["update"]["state"] == "idle"
                    && u["params"]["update"]["stopReason"] == "cancelled"
            },
            |_, _| json!({}),
        )
        .await;
    let _ = resumed.child.kill().await;
}

#[tokio::test]
async fn acp_v2_baseline_held_prompts_cancel_elicitation_fail_closed_and_transport_loss() {
    let fixture = TestFixture::new("v2");
    fixture.suppress_official_extensions();
    let server = build_v2_baseline_server();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    let init = client.initialize_v2().await;
    assert_eq!(init["result"]["protocolVersion"], 2);
    assert!(init["result"]["capabilities"]["session"].is_object());

    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let config_options = created["result"]["configOptions"].as_array().unwrap();
    assert!(
        config_options
            .iter()
            .any(|opt| opt["configId"] == "thought_level")
    );

    let export_path = verify_v2_config_and_slash_commands(&mut client, &fixture, &session_id).await;
    verify_v2_held_prompts_and_transport_loss(&mut client, &fixture, &session_id).await;
    let _ = fs::metadata(&export_path).unwrap();
    verify_v2_resume_and_cancel(&fixture, &session_id).await;
}

fn handle_v2_batch_form(method: &str, params: &Value, form_count: &AtomicUsize) -> Value {
    if method != "elicitation/create" {
        return json!({});
    }
    form_count.fetch_add(1, Ordering::Relaxed);
    assert_eq!(params["message"], "Answer these questions.");
    let properties = params["requestedSchema"]["properties"].as_object().unwrap();
    assert_eq!(properties["question_1"]["type"], "string");
    assert_eq!(properties["question_2"]["type"], "array");
    assert_eq!(properties["question_2_other"]["type"], "string");
    assert!(properties.get("question_3_other").is_none());
    json!({
        "action": "accept",
        "content": {
            "question_1": "v1 rollout",
            "question_2": ["lint"],
            "question_2_other": "manual audit",
            "question_3_note": "decide later"
        }
    })
}

#[tokio::test]
async fn acp_v2_delivers_question_batch_in_one_form() {
    let fixture = TestFixture::new("v2-form-batch");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "ask-v2-batch".to_owned(),
                name: "ask".to_owned(),
                args: json!({
                    "questions": [
                        { "question": "Name the release?" },
                        {
                            "question": "Which validations?",
                            "options": [
                                { "label": "lint", "description": "Run static checks." },
                                { "label": "tests", "description": "Run executable checks." }
                            ],
                            "allow_multiple": true,
                            "allow_freeform": true
                        },
                        {
                            "question": "Rollout target?",
                            "options": [
                                { "label": "staging", "description": "Deploy only to staging." },
                                { "label": "production", "description": "Deploy to production." }
                            ],
                            "allow_freeform": false
                        }
                    ]
                }),
            },
            MockTurnReply::Text {
                text: "Batch answers received.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    client
        .call("initialize", json!({ "protocolVersion": 2, "info": { "name": "test-client", "version": "1.0" }, "capabilities": { "elicitation": { "form": {} } } }), |_, _| json!({}))
        .await;
    let session_id = client.new_session(&fixture.root).await;
    let form_count = Arc::new(AtomicUsize::new(0));
    let prompt_forms = Arc::clone(&form_count);
    let prompt_resp = client
        .call("session/prompt", json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "Ask the batch" }] }), move |method, params| handle_v2_batch_form(method, params, &prompt_forms))
        .await;
    assert!(prompt_resp["result"]["messageId"].as_str().is_some());
    let update_forms = Arc::clone(&form_count);
    client
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "state_update"
                    && u["params"]["update"]["state"] == "idle"
                    && u["params"]["update"]["stopReason"] == "end_turn"
            },
            move |method, params| handle_v2_batch_form(method, params, &update_forms),
        )
        .await;
    assert_eq!(form_count.load(Ordering::Relaxed), 1);
    assert!(
        client
            .notifications
            .iter()
            .any(|u| u["params"]["update"]["state"] == "requires_action")
    );
    assert!(
        client
            .notifications
            .iter()
            .any(|u| u["params"]["update"]["state"] == "running")
    );
    let answer_output = lh_e2e::mock_llm::tool_output(&server, "ask-v2-batch");
    assert!(answer_output.contains("Q: Name the release?\nA: v1 rollout"));
    assert!(answer_output.contains("Q: Which validations?\nA:\n- lint\n- manual audit"));
    assert!(answer_output.contains("Q: Rollout target?\nA: (unanswered)\nNote: decide later"));
    let _ = client.child.kill().await;
}
