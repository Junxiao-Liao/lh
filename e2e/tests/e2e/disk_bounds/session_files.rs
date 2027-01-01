use std::fs;

use lh_e2e::fixtures::TestFixture;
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
    fixture.configure_key("storage.max_session_age_days", "90");
    let output = fixture.run_exec(&["--json", "expire me"]);
    let id = serde_json::from_slice::<Value>(&output.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(fixture.set_session_last_used(&id, 1));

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

#[tokio::test]
async fn a_session_with_old_debug_files_opens_and_takes_them_along_when_deleted() {
    let fixture = TestFixture::new("old-debug-files");
    fixture.suppress_official_extensions();
    let replies = ["one", "two"].map(|text| MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    });
    let server = MockLlmServer::start_texts(replies.into());
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_key_async("storage.max_session_age_days", "90")
        .await;
    fixture.run_exec(&["--json", "go"]);
    let id = fixture.only_session_id();
    let directory = fixture.session_dir(&id);
    fs::create_dir_all(&directory).unwrap();
    let old_files = ["debug.jsonl", "debug.1.jsonl"].map(|name| directory.join(name));
    for file in &old_files {
        fs::write(file, "{\"kind\":\"error\"}\n").unwrap();
    }

    fixture.run_exec(&["--json", "--session", &id, "go on"]);
    for file in &old_files {
        let text = fs::read_to_string(file).unwrap();
        assert_eq!(text, "{\"kind\":\"error\"}\n", "{}", file.display());
    }

    fixture.set_session_last_used(&id, 1).await;
    let pruned = fixture.run_lh(&["storage", "prune"]);
    assert!(pruned.status.success(), "{pruned:?}");
    assert!(!fixture.session_db(&id).exists(), "{pruned:?}");
    assert!(!directory.exists(), "{pruned:?}");
}
