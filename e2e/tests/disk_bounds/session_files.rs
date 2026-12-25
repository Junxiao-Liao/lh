use std::fs;

use lh_e2e::fixtures::{TestFixture, execute_statements};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::Value;

#[test]
fn pruning_a_session_removes_every_file_that_belongs_to_it() {
    let fixture = TestFixture::new("prune-session-files");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "soon expired".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let output = fixture.run_exec(&["--json", "expire me"]);
    let id = serde_json::from_slice::<Value>(&output.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(execute_statements(
        &fixture.sessions_dir().join(format!("{id}.db")),
        &["UPDATE session_metadata SET updated_at_ms = 1"],
    ));

    let pruned = fixture.run_lh(&["storage", "prune"]);
    assert!(
        pruned.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&pruned.stderr)
    );
    let left_behind: Vec<String> = fs::read_dir(fixture.sessions_dir())
        .unwrap()
        .filter_map(|entry| entry.unwrap().file_name().into_string().ok())
        .filter(|name| name.starts_with(&id))
        .collect();
    assert!(left_behind.is_empty(), "left behind: {left_behind:?}");
}
