use std::{
    fs,
    path::{Path, PathBuf},
};

use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

fn assert_write_ahead_log_is_empty(database: &Path) {
    let mut wal_name = database.as_os_str().to_os_string();
    wal_name.push("-wal");
    let wal_path = PathBuf::from(wal_name);
    if wal_path.exists() {
        let wal_len = fs::metadata(&wal_path).unwrap().len();
        assert_eq!(
            wal_len,
            0,
            "expected truncated WAL for {}, found {wal_len} bytes",
            database.display()
        );
    }
}

#[test]
fn clean_exit_truncates_session_and_config_wal_files() {
    let fixture = TestFixture::new("wal-truncate");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "wal truncated ok".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let output = fixture.run_exec(&["--json", "checkpoint wal on clean exit"]);
    let session_id = serde_json::from_slice::<Value>(&output.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let session_db = fixture.sessions_dir().join(format!("{session_id}.db"));
    assert!(session_db.is_file());
    for db in [
        session_db,
        fixture.project_config_db(),
        fixture.global_config_db(),
    ] {
        assert_write_ahead_log_is_empty(&db);
    }
}

fn text_reply(text: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    }
}

fn assert_finished_research_leaves_no_wal(
    tag: &str,
    research_replies: Vec<MockTurnReply>,
    expected_state: &str,
) {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    let turns = std::iter::once(MockTurnReply::ToolCall {
        call_id: "research".to_owned(),
        name: "deep_research".to_owned(),
        args: json!({
            "action": "run",
            "question": "which file is documented",
            "depth": "quick",
            "search_tools": [],
            "fetch_tools": []
        }),
    })
    .chain(research_replies)
    .chain([text_reply("research handled")])
    .collect();
    let server = MockLlmServer::start(turns, "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&["--json", "--allow-mutations", "run deep research"]);

    let run_db = fs::read_dir(fixture.deep_research_dir())
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .find(|path| path.extension().is_some_and(|extension| extension == "db"))
        .expect("deep research run database");
    assert_write_ahead_log_is_empty(&run_db);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    assert_eq!(
        runtime.block_on(query_strings(
            &run_db,
            "SELECT state FROM deep_research_run"
        )),
        vec![expected_state.to_owned()]
    );
}

#[test]
fn completed_deep_research_leaves_no_wal() {
    assert_finished_research_leaves_no_wal(
        "wal-research-completed",
        vec![
            text_reply(
                r#"{"outline":["Answer"],"gaps":[{"id":"g1","description":"find the file","priority":1}]}"#,
            ),
            text_reply(r#"{"searches":[],"fetches":[],"reads":[{"path":"AGENTS.md"}]}"#),
            text_reply(r#"{"answered_gap_ids":["g1"],"reason":"found"}"#),
            text_reply(r#"{"summary":"AGENTS.md is documented","sections":[],"limitations":[]}"#),
        ],
        "completed",
    );
}

#[test]
fn failed_deep_research_leaves_no_wal() {
    assert_finished_research_leaves_no_wal(
        "wal-research-failed",
        vec![MockTurnReply::Status {
            status: 500,
            content_type: "application/json",
            body: "{\"error\":\"upstream exploded\"}".to_owned(),
        }],
        "failed",
    );
}
