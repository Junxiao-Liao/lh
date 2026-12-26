use std::{process::Stdio, time::Duration};

use futures_util::future::join_all;
use lh_e2e::acp_client::AcpClient;
use lh_e2e::fixtures::{TestFixture, apply_isolated_env_tokio};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::json;

use super::{
    acp_initialize, acp_prompt_text, config_options_json, find_config_option, select_values,
};

#[tokio::test]
async fn acp_parallel_startup_creates_distinct_sessions_without_internal_errors() {
    let fixture = TestFixture::new("parallel-startup");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut warm = fixture.spawn_acp().await;
    warm.initialize_v2().await;
    let warm_created = warm
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(warm_created.get("error").is_none());
    let _ = warm.child.kill().await;
    let _ = warm.child.wait().await;

    let mut clients = join_all((0..8).map(|_| {
        let root = fixture.root.clone();
        let home = fixture.home.clone();
        async move { AcpClient::spawn(&root, &home).await }
    }))
    .await;
    for client in &mut clients {
        assert!(client.initialize_v2().await.get("error").is_none());
    }
    let created = join_all(clients.iter_mut().map(|client| {
        let root = fixture.root.clone();
        async move {
            client
                .call(
                    "session/new",
                    json!({ "cwd": root, "mcpServers": [] }),
                    |_, _| json!({}),
                )
                .await
        }
    }))
    .await;
    let mut ids = std::collections::BTreeSet::new();
    for response in &created {
        assert!(
            response.get("error").is_none(),
            "parallel session/new: {response:?}"
        );
        let id = response["result"]["sessionId"].as_str().unwrap().to_owned();
        assert!(ids.insert(id.clone()));
        assert!(
            fixture.sessions_dir().join(format!("{id}.db")).is_file(),
            "session database missing for {id}"
        );
    }
    assert_eq!(ids.len(), 8);
    for client in &mut clients {
        let _ = client.child.kill().await;
        let _ = client.child.wait().await;
    }
}

#[tokio::test]
async fn acp_without_provider_credentials_omits_default_model_choice() {
    let fixture = TestFixture::new("unconfigured-credentials");
    fixture.suppress_official_extensions();
    let mut cmd = tokio::process::Command::new(lh_e2e::lh_bin());
    cmd.arg("acp")
        .current_dir(&fixture.root)
        .env("OPENROUTER_API_KEY", "   ")
        .env("OPENAI_API_KEY", "\t")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("GEMINI_API_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    apply_isolated_env_tokio(&mut cmd, &fixture.home);
    let mut child = cmd.spawn().unwrap();
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut client = AcpClient::from_child(child, stdin, stdout);
    client.initialize_v2().await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(created.get("error").is_none());
    let options = config_options_json(&created);
    assert!(find_config_option(&options, "model").is_none());
    assert!(
        !options
            .iter()
            .flat_map(select_values)
            .any(|value| value == "default")
    );
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn a_side_question_ends_when_the_client_cancels() {
    let fixture = TestFixture::new("acp-side-question-cancel");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![MockTurnReply::Hold]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session = client.new_session(&fixture.root).await;
    let asked = client
        .send_request(
            "session/prompt",
            json!({ "sessionId": session, "prompt": [{ "type": "text", "text": "/btw how far?" }] }),
        )
        .await;
    server
        .wait_for_requests_async(1, Duration::from_secs(5))
        .await;
    client
        .notify("session/cancel", json!({ "sessionId": session }))
        .await;
    let answer = client.wait_for_id(asked, &mut |_, _| json!({})).await;
    assert_eq!(answer["result"]["stopReason"], "cancelled", "{answer}");
    let _ = client.child.kill().await;
}

async fn deep_research_names_the_app_that_has_it(version: u64) {
    let fixture = TestFixture::new(&format!("acp-deep-research-moved-v{version}"));
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    acp_initialize(&mut client, version).await;
    let session = client.new_session(&fixture.root).await;

    let answer = acp_prompt_text(&mut client, &session, "/help").await;
    assert!(answer.get("error").is_none(), "{answer}");
    client
        .collect_notifications(Duration::from_millis(500))
        .await;
    let listed = format!("{answer}{}", json!(client.notifications));
    assert!(
        listed.contains("subtask") && !listed.contains("deep-research"),
        "{listed}"
    );

    client.notifications.clear();
    let answer = acp_prompt_text(&mut client, &session, "/deep-research why").await;
    client
        .collect_notifications(Duration::from_millis(500))
        .await;
    let shown = format!("{answer}{}", json!(client.notifications));
    assert!(
        shown.contains(
            "Deep research is now part of acpc. Start acpc and use /deep-research there."
        ),
        "{shown}"
    );
    assert_eq!(server.request_count(), 0);
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_deep_research_names_the_app_that_has_it_v1() {
    deep_research_names_the_app_that_has_it(1).await;
}

#[tokio::test]
async fn acp_deep_research_names_the_app_that_has_it_v2() {
    deep_research_names_the_app_that_has_it(2).await;
}

#[tokio::test]
async fn text_that_only_looks_like_a_command_reaches_the_model() {
    let fixture = TestFixture::new("acp-leading-slash");
    fixture.suppress_official_extensions();
    let reply = |text: &str| MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    };
    let server = MockLlmServer::start_texts(vec![reply("PATH_READ"), reply("WORD_READ")]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session = client.new_session(&fixture.root).await;
    for message in ["/etc/hosts is wrong", "/nothing-like-this is wrong"] {
        let answer = acp_prompt_text(&mut client, &session, message).await;
        assert_eq!(answer["result"]["stopReason"], "end_turn", "{answer}");
        let sent = server.recorded_requests().join("\n");
        assert!(sent.contains(message), "{sent}");
    }
    client.notifications.clear();
    acp_prompt_text(&mut client, &session, "/tree").await;
    client
        .collect_notifications(Duration::from_millis(500))
        .await;
    let tree = json!(client.notifications).to_string();
    for shown in ["/etc/hosts is wrong", "PATH_READ", "WORD_READ"] {
        assert!(tree.contains(shown), "{shown} is missing in {tree}");
    }
    let _ = client.child.kill().await;
}
