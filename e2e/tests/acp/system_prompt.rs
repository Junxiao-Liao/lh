use std::{fs, time::Duration};

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{
    MockLlmServer, MockTurnReply, captured_json_requests, request_role_text, request_system_text,
};
use serde_json::json;

use super::{acp_initialize, acp_prompt_text, acp_text_prompt};

#[tokio::test]
async fn acp_system_prompt_capabilities_and_validation_v1_v2() {
    let fixture = TestFixture::new("acp-system-prompt-validation");
    fixture.suppress_official_extensions();
    for version in [1, 2] {
        let mut client = fixture.spawn_acp().await;
        let init = acp_initialize(&mut client, version).await;
        assert!(
            init.get("error").is_none(),
            "v{version} initialize failed: {init}"
        );
        if version == 1 {
            let caps = &init["result"]["agentCapabilities"];
            assert_eq!(caps["mcpCapabilities"]["stdio"], false);
            assert_eq!(caps["sessionCapabilities"]["systemPrompt"], json!({}));
            assert_eq!(caps["sessionCapabilities"]["fork"], json!({}));
        } else {
            let caps = &init["result"]["capabilities"];
            assert_eq!(caps["session"]["systemPrompt"], json!({}));
            assert_eq!(caps["session"]["fork"], json!({}));
            assert!(caps["session"].get("mcp").is_none());
        }
        for system_prompt in [
            json!({ "mode": "override", "content": [{ "type": "text", "text": "replacement" }] }),
            json!({ "mode": "append", "content": [{ "type": "image", "data": "AA==", "mimeType": "image/png" }] }),
        ] {
            let response = client
                .call(
                    "session/new",
                    json!({ "cwd": fixture.root, "mcpServers": [], "systemPrompt": system_prompt }),
                    |_, _| json!({}),
                )
                .await;
            assert_eq!(response["error"]["code"], -32602);
        }
        let _ = client.child.kill().await;
    }
}

#[tokio::test]
async fn acp_system_prompt_append_resume_load_replace_and_fork_v1() {
    let fixture = TestFixture::new("acp-system-prompt-v1");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "system prompt fixture reply".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    assert!(acp_initialize(&mut client, 1).await.get("error").is_none());
    let created = client
        .call(
            "session/new",
            json!({
                "cwd": fixture.root,
                "mcpServers": [],
                "systemPrompt": {
                    "mode": "append",
                    "content": [
                        { "type": "text", "text": "ACP_SYSTEM_ONE" },
                        { "type": "text", "text": "   " },
                        { "type": "text", "text": "ACP_SYSTEM_TWO" }
                    ]
                }
            }),
            |_, _| json!({}),
        )
        .await;
    let source_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    assert!(
        acp_prompt_text(&mut client, &source_id, "first clean user message")
            .await
            .get("error")
            .is_none()
    );
    client.close_session(&source_id).await;

    assert!(
        client
            .call(
                "session/resume",
                json!({ "sessionId": source_id, "cwd": fixture.root }),
                |_, _| json!({})
            )
            .await
            .get("error")
            .is_none()
    );
    assert!(
        acp_prompt_text(&mut client, &source_id, "resume user message")
            .await
            .get("error")
            .is_none()
    );
    client.close_session(&source_id).await;

    assert!(
        client
            .call(
                "session/load",
                json!({ "sessionId": source_id, "cwd": fixture.root, "mcpServers": [] }),
                |_, _| json!({})
            )
            .await
            .get("error")
            .is_none()
    );
    assert!(
        acp_prompt_text(&mut client, &source_id, "load user message")
            .await
            .get("error")
            .is_none()
    );
    client.close_session(&source_id).await;

    assert!(client.call("session/resume", json!({ "sessionId": source_id, "cwd": fixture.root, "systemPrompt": acp_text_prompt("ACP_SYSTEM_REPLACEMENT") }), |_, _| json!({})).await.get("error").is_none());
    assert!(
        acp_prompt_text(&mut client, &source_id, "replacement user message")
            .await
            .get("error")
            .is_none()
    );
    client.close_session(&source_id).await;

    let forked = client
        .call(
            "session/fork",
            json!({ "sessionId": source_id, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let inherited_fork_id = forked["result"]["sessionId"].as_str().unwrap().to_owned();
    assert!(
        acp_prompt_text(&mut client, &inherited_fork_id, "inherited fork message")
            .await
            .get("error")
            .is_none()
    );
    client.close_session(&inherited_fork_id).await;

    let explicit_fork = client.call("session/fork", json!({ "sessionId": source_id, "cwd": fixture.root, "mcpServers": [], "systemPrompt": acp_text_prompt("ACP_SYSTEM_FORK") }), |_, _| json!({})).await;
    let explicit_fork_id = explicit_fork["result"]["sessionId"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        acp_prompt_text(&mut client, &explicit_fork_id, "explicit fork message")
            .await
            .get("error")
            .is_none()
    );
    client.close_session(&explicit_fork_id).await;

    assert!(
        client
            .call(
                "session/resume",
                json!({ "sessionId": source_id, "cwd": fixture.root }),
                |_, _| json!({})
            )
            .await
            .get("error")
            .is_none()
    );
    assert!(
        acp_prompt_text(&mut client, &source_id, "source after fork message")
            .await
            .get("error")
            .is_none()
    );

    let requests = captured_json_requests(&server);
    assert!(requests.len() >= 7);
    let first_system = request_system_text(&requests[0]);
    let one = first_system.find("ACP_SYSTEM_ONE").unwrap();
    let two = first_system.find("ACP_SYSTEM_TWO").unwrap();
    let skills = first_system
        .find("Skills (load with the skill tool):")
        .unwrap();
    assert!(one < two && two < skills);
    assert!(!request_role_text(&requests[0], "user").contains("ACP_SYSTEM_ONE"));
    for index in [1, 2] {
        let sys = request_system_text(&requests[index]);
        assert!(sys.contains("ACP_SYSTEM_ONE") && sys.contains("ACP_SYSTEM_TWO"));
    }
    assert_eq!(
        request_system_text(&requests[3])
            .matches("ACP_SYSTEM_REPLACEMENT")
            .count(),
        1
    );
    assert_eq!(
        request_system_text(&requests[4])
            .matches("ACP_SYSTEM_REPLACEMENT")
            .count(),
        1
    );
    assert_eq!(
        request_system_text(&requests[5])
            .matches("ACP_SYSTEM_FORK")
            .count(),
        1
    );
    assert_eq!(
        request_system_text(&requests[6])
            .matches("ACP_SYSTEM_REPLACEMENT")
            .count(),
        1
    );
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_system_prompt_resume_inherits_sections_v2() {
    let fixture = TestFixture::new("acp-system-prompt-v2");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "v2 system prompt fixture reply".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    assert!(acp_initialize(&mut client, 2).await.get("error").is_none());
    let created = client
        .call("session/new", json!({ "cwd": fixture.root, "mcpServers": [], "systemPrompt": acp_text_prompt("ACP_SYSTEM_V2") }), |_, _| json!({}))
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    assert!(
        acp_prompt_text(&mut client, &session_id, "v2 first user message")
            .await
            .get("error")
            .is_none()
    );
    server
        .wait_for_requests_async(1, Duration::from_secs(5))
        .await;
    client.close_session(&session_id).await;
    assert!(client.call("session/resume", json!({ "sessionId": session_id, "cwd": fixture.root, "replayFrom": { "type": "start" } }), |_, _| json!({})).await.get("error").is_none());
    assert!(
        acp_prompt_text(&mut client, &session_id, "v2 resumed user message")
            .await
            .get("error")
            .is_none()
    );
    server
        .wait_for_requests_async(2, Duration::from_secs(5))
        .await;
    let requests = captured_json_requests(&server);
    for request in &requests[..2] {
        assert!(request_system_text(request).contains("ACP_SYSTEM_V2"));
        assert!(!request_role_text(request, "user").contains("ACP_SYSTEM_V2"));
    }
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_direct_skill_invocation_expands_into_user_prompt() {
    let fixture = TestFixture::new("acp-direct-skill");
    fixture.suppress_official_extensions();
    let skill_dir = fixture.root.join(".agents/skills/round-five-nested");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: round-five-nested\ndescription: A direct ACP fixture\n---\n\nROUND_FIVE_ACP_SKILL_BODY unique marker.\n",
    )
    .unwrap();
    let nested = fixture.root.join("a/b");
    fs::create_dir_all(&nested).unwrap();

    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "ACP direct skill finished.".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    assert_eq!(client.initialize_v1().await["result"]["protocolVersion"], 1);
    let session_id = client.new_session(&nested).await;
    client
        .collect_notifications(Duration::from_millis(500))
        .await;
    let available = client
        .notifications
        .iter()
        .find(|msg| msg["params"]["update"]["sessionUpdate"] == "available_commands_update")
        .unwrap();
    assert!(
        available["params"]["update"]["availableCommands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "round-five-nested")
    );

    let prompt_resp =
        acp_prompt_text(&mut client, &session_id, "/round-five-nested fixture-arg").await;
    assert_eq!(prompt_resp["result"]["stopReason"], "end_turn");
    let user_texts: Vec<String> = captured_json_requests(&server)
        .iter()
        .map(|request| request_role_text(request, "user"))
        .collect::<Vec<_>>();
    assert!(user_texts.iter().any(
        |t| t.contains("ROUND_FIVE_ACP_SKILL_BODY unique marker") && t.contains("fixture-arg")
    ));
    let _ = client.child.kill().await;
}
