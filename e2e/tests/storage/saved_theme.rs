use lh_core::api::config::WriteScope;
use lh_e2e::{
    acp_client::AcpClient,
    fixtures::TestFixture,
    mock_llm::{MockLlmServer, MockTurnReply},
};
use serde_json::json;

#[tokio::test]
async fn a_saved_theme_stops_no_command_outside_the_terminal_app() {
    let fixture = TestFixture::new("saved-theme");
    let server = MockLlmServer::start_texts(vec![MockTurnReply::Text {
        text: "ready".to_owned(),
        delay_ms: 0,
    }]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_scoped_async("theme", "light", WriteScope::Global)
        .await;

    fixture.run_exec(&["--json", "hello"]);
    for args in [
        ["list"].as_slice(),
        &["ext", "config", "mockprov"],
        &["ext", "enable", "mockprov"],
    ] {
        let output = fixture.run_lh(args);
        assert!(output.status.success(), "{args:?}: {output:?}");
    }
    let login = fixture.run_lh(&["login", "nobody"]);
    let refusal = String::from_utf8_lossy(&login.stderr);
    assert!(refusal.contains("nobody"), "{refusal}");

    let mut client = AcpClient::spawn(&fixture.root, &fixture.home).await;
    client.initialize_v1().await;
    let opened = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(opened["result"]["sessionId"].is_string(), "{opened}");
}
