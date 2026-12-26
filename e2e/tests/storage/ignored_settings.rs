use lh_core::api::config::WriteScope;
use lh_e2e::{
    fixtures::{TestFixture, execute_statements, query_strings},
    mock_llm::{MockLlmServer, MockTurnReply},
    pty::{focused_pane_column, status_line, wait_for, wait_for_screen},
};

async fn fixture_with_strange_settings(tag: &str, server: &MockLlmServer) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_scoped_async("approval.mode", "yolo", WriteScope::Global)
        .await;
    let store = |key: &str, value: &str| {
        format!(
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('{key}', '{value}', 7)"
        )
    };
    let statements = [
        store("approval.mode", "ask_twice"),
        store("edit.mode", "telepathy"),
        store("storage.max_research", "1"),
        store("subagents.general.enabled", "off"),
    ];
    execute_statements(
        &fixture.project_config_db(),
        &statements.iter().map(String::as_str).collect::<Vec<_>>(),
    )
    .await;
    fixture
}

fn answers(count: usize) -> Vec<MockTurnReply> {
    vec![
        MockTurnReply::Text {
            text: "answered".to_owned(),
            delay_ms: 0,
        };
        count
    ]
}

#[tokio::test]
async fn settings_that_cannot_be_used_are_named_and_the_rest_works() {
    let server = MockLlmServer::start_texts(answers(1));
    let fixture = fixture_with_strange_settings("ignored-settings", &server).await;
    let run = fixture.run_exec(&["--json", "hello"]);
    assert!(String::from_utf8_lossy(&run.stdout).contains("answered"));
    let told = String::from_utf8_lossy(&run.stderr);
    assert!(
        told.contains(
            "Ignored settings: approval.mode (cannot be read, manual is used), edit.mode (cannot be read, exact is used), storage.max_research (unknown), subagents.general.enabled (cannot be read, false is used)"
        ),
        "{told}"
    );
    assert_eq!(
        query_strings(
            &fixture.project_config_db(),
            "SELECT value FROM configuration WHERE updated_at_ms = 7 ORDER BY key",
        )
        .await,
        ["ask_twice", "telepathy", "1", "off"]
    );
    let tools = server.captured_json_requests()[0]["tools"].to_string();
    assert!(tools.contains(r#""enum":["explore"]"#), "{tools}");
    let pruned = fixture.run_lh(&["storage", "prune"]);
    let refused = String::from_utf8_lossy(&pruned.stderr);
    assert!(
        !pruned.status.success() && refused.contains("storage.max_research (unknown)"),
        "{refused}"
    );
}

#[tokio::test]
async fn an_unreadable_approval_mode_asks_and_unknown_settings_can_be_removed() {
    let server = MockLlmServer::start_texts(answers(1));
    let fixture = fixture_with_strange_settings("ignored-settings-tui", &server).await;
    let mut pty = fixture.spawn_tui(120, 35);
    let start = wait_for(&mut pty, "Ignored settings: ");
    assert!(status_line(&start).contains("manual"), "{start}");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "› config");
    pty.write("\x1b[F").unwrap();
    wait_for(&mut pty, "Unused settings");
    pty.write("\x1b[C").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| focused_pane_column(screen).is_some_and(|column| column > 20),
        "the settings of the page",
    );
    pty.write("\x1b[F").unwrap();
    let unknown = wait_for(&mut pty, "This version of lh does not have this setting.");
    assert!(unknown.contains("storage.max_research"), "{unknown}");
    pty.write("\x12").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("Unused settings"),
        "the unknown setting is gone",
    );
    assert_eq!(fixture.project_config_value("storage.max_research"), None);
    assert_eq!(
        fixture.project_config_value("approval.mode").as_deref(),
        Some("ask_twice")
    );
}
