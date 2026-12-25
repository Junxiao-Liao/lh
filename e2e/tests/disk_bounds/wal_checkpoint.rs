use std::{
    fs,
    path::{Path, PathBuf},
};

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::Value;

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
