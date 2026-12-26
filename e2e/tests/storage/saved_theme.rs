use lh_core::api::config::WriteScope;
use lh_e2e::{
    acp_client::AcpClient,
    fixtures::TestFixture,
    mock_llm::{MockLlmServer, MockTurnReply},
    pty::{wait_for, wait_for_screen},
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

#[test]
fn a_theme_with_a_wrong_color_is_offered_and_names_it() {
    let fixture = TestFixture::new("theme-mistake");
    fixture.configured_mock();
    let themes = fixture.roots().global_dir().join("themes");
    std::fs::create_dir_all(&themes).unwrap();
    std::fs::write(
        themes.join("mine.toml"),
        "text = \"white\"\ntext-strong = \"white\"\ntext-muted = \"gray\"\ntext-faint = \"gray\"\naccent = \"cyanide\"\nsuccess = \"green\"\nwarning = \"yellow\"\nerror = \"red\"\ndiff-add = \"green\"\ndiff-remove = \"red\"\nsurface = \"black\"\nsurface-raised = \"black\"\nborder-focus = \"cyan\"\n",
    )
    .unwrap();
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "lh › config");
    pty.write("\x1b[F\x1b[Z").unwrap();
    wait_for(&mut pty, "Color theme");
    pty.write("\x1b[C\r").unwrap();
    wait_for(&mut pty, "mine");
    pty.write("\x1b[F\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("theme mine: default color for accent, border"),
        "the wrong colors by name",
    );
    assert_eq!(
        fixture
            .scoped_config_value("theme", WriteScope::Project)
            .or_else(|| fixture.scoped_config_value("theme", WriteScope::Global)),
        Some("mine".to_owned())
    );
}
