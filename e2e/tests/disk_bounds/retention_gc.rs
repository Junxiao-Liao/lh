use std::fs;

use lh_e2e::fixtures::{TestFixture, execute_statements};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

#[tokio::test]
async fn storage_status_and_prune_report_reclaim_caches_and_skip_active_locked_session() {
    let fixture = TestFixture::new("storage-gc-cli");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "active session".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "expired session".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut active_client = fixture.spawn_acp().await;
    active_client.initialize_v1().await;
    let active_id = active_client.new_session(&fixture.root).await;
    active_client
        .call(
            "session/prompt",
            json!({ "sessionId": active_id, "prompt": [{ "type": "text", "text": "keep alive" }] }),
            |_, _| json!({}),
        )
        .await;

    let old_out = fixture.run_exec(&["--json", "expire me"]);
    let old_id = serde_json::from_slice::<Value>(&old_out.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let old_db = fixture.sessions_dir().join(format!("{old_id}.db"));
    execute_statements(&old_db, &["UPDATE session_metadata SET updated_at_ms = 1"]).await;
    execute_statements(&fixture.project_config_db(), &["INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('storage.max_session_age_days', '1', 1)"]).await;

    let cache_file = fixture.roots().sandbox_cache_dir().join("stale-cache.bin");
    fs::create_dir_all(cache_file.parent().unwrap()).unwrap();
    fs::write(&cache_file, vec![0u8; 4096]).unwrap();

    let status = fixture.run_lh(&["storage", "status", "--all-projects"]);
    assert!(
        status.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&status.stderr)
    );
    let status_out = String::from_utf8_lossy(&status.stdout);
    assert!(
        status_out.contains("lh storage usage:") && status_out.contains("caches:"),
        "status:\n{status_out}"
    );

    let dry_run = fixture.run_lh(&["storage", "prune", "--caches", "--dry-run"]);
    assert!(
        dry_run.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&dry_run.stderr)
    );
    assert!(String::from_utf8_lossy(&dry_run.stdout).contains("dry run"));
    assert!(old_db.is_file() && cache_file.is_file());

    let pruned = fixture.run_lh(&["storage", "prune", "--caches"]);
    assert!(
        pruned.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&pruned.stderr)
    );
    assert!(String::from_utf8_lossy(&pruned.stdout).contains("pruned"));
    assert!(
        !cache_file.exists(),
        "expected --caches prune to clear sandbox cache"
    );
    assert!(!old_db.exists(), "expected expired session to be pruned");
    assert!(
        fixture
            .sessions_dir()
            .join(format!("{active_id}.db"))
            .is_file(),
        "active locked session must not be pruned"
    );

    active_client.close_session(&active_id).await;
    let _ = active_client.child.kill().await;
}
