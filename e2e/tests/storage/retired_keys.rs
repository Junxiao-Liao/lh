use lh_core::api::config::WriteScope;
use lh_e2e::{
    fixtures::{TestFixture, execute_statements, query_strings},
    mock_llm::{MockLlmServer, MockTurnReply},
};

const RETIRED: [(&str, &str); 4] = [
    ("deep_research.default_depth", "very_deep"),
    ("deep_research.model", "gone/model"),
    ("deep_research.search_tools", "none"),
    ("storage.max_deep_research_runs_per_project", "many"),
];

fn text_reply(text: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    }
}

#[tokio::test]
async fn settings_of_deep_research_are_ignored_and_stay_stored() {
    let fixture = TestFixture::new("retired-keys");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(["first", "second"].map(text_reply).into());
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let inserts = RETIRED.map(|(key, value)| {
        format!(
            "INSERT INTO configuration (key, value, updated_at_ms) VALUES ('{key}', '{value}', 7)"
        )
    });
    let statements: Vec<&str> = inserts.iter().map(String::as_str).collect();
    let databases = [fixture.project_config_db(), fixture.global_config_db()];
    for database in &databases {
        execute_statements(database, &statements).await;
    }

    fixture.run_exec(&["--json", "use the old settings"]);
    fixture
        .configure_scoped_async("edit.mode", "patch", WriteScope::Project)
        .await;
    fixture.run_exec(&["--json", "use them after a change"]);
    assert!(fixture.run_lh(&["storage", "prune"]).status.success());

    for database in &databases {
        let stored = query_strings(
            database,
            "SELECT key || '=' || value FROM configuration WHERE updated_at_ms = 7 ORDER BY key",
        )
        .await;
        assert_eq!(stored, RETIRED.map(|(key, value)| format!("{key}={value}")));
    }

    execute_statements(
        &fixture.project_config_db(),
        &["INSERT INTO configuration (key, value, updated_at_ms) VALUES ('storage.max_research', '1', 7)"],
    )
    .await;
    let refused = fixture.run_exec_raw(&["--json", "use an unknown setting"], None, &[]);
    let error = format!(
        "{}{}",
        String::from_utf8_lossy(&refused.stdout),
        String::from_utf8_lossy(&refused.stderr)
    );
    assert!(
        !refused.status.success() && error.contains("storage.max_research"),
        "{error}"
    );
}
