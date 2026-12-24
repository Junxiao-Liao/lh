use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use lh_e2e::fixtures::{
    TestFixture, apply_isolated_env_tokio, execute_statements, query_count, query_strings,
    user_version,
};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

use super::migration_v1_fixture::{
    assert_migrated_deep_research, assert_migrated_project_user_and_auth, assert_migrated_session,
    downgrade_deep_research_v1, downgrade_project_and_user_v1, downgrade_session_v1,
};

async fn seed_mock_auth_credential(fixture: &TestFixture) {
    fixture.ensure_databases_initialized();
    let mut cmd = tokio::process::Command::new(lh_e2e::lh_bin());
    cmd.args(["login", "mock"])
        .current_dir(&fixture.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    apply_isolated_env_tokio(&mut cmd, &fixture.home);
    let mut child = cmd.spawn().unwrap();
    if let Some(mut stdin) = child.stdin.take() {
        use tokio::io::AsyncWriteExt as _;
        let _ = stdin.write_all(b"fixture-key\n").await;
    }
    let status = child.wait().await.unwrap();
    assert!(status.success(), "lh login mock failed: {status}");
}

fn find_only_db(dir: &Path, label: &str) -> PathBuf {
    fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", dir.display()))
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .find(|path| path.extension().is_some_and(|extension| extension == "db"))
        .unwrap_or_else(|| panic!("missing {label} database in {}", dir.display()))
}

fn build_v1_migration_server(legacy_run_id: &str, passage_id: &str) -> MockLlmServer {
    MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "seed-deep-research".to_owned(),
                name: "deep_research".to_owned(),
                args: json!({
                    "action": "run",
                    "question": "create a migration schema fixture",
                    "depth": "quick",
                    "search_tools": [],
                    "fetch_tools": []
                }),
            },
            MockTurnReply::Hold,
            MockTurnReply::ToolCall {
                call_id: "migration-read-1".to_owned(),
                name: "deep_research".to_owned(),
                args: json!({ "action": "read_passage", "run_id": legacy_run_id, "passage_id": passage_id }),
            },
            MockTurnReply::Text {
                text: "migration complete".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::ToolCall {
                call_id: "migration-read-2".to_owned(),
                name: "deep_research".to_owned(),
                args: json!({ "action": "read_passage", "run_id": legacy_run_id, "passage_id": passage_id }),
            },
            MockTurnReply::Text {
                text: "migration complete".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    )
}

async fn seed_and_interrupt_v1_fixture(fixture: &TestFixture, server: &MockLlmServer) {
    let source = fixture.write_extension(
        "mockauth-api-ext",
        &format!(
            "name = \"mockauth\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"{}\"\nformat = \"chat-completions\"\n[provider.auth]\nkind = \"api-key\"\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n",
            server.base_url()
        ),
        "return {}\n",
    );
    fixture.install_extension(&source, Some("mockauth"));
    fixture.configure_model("mock/m1").await;

    let mut cmd = tokio::process::Command::new(lh_e2e::lh_bin());
    cmd.args([
        "exec",
        "--json",
        "--allow-mutations",
        "create the migration schema fixture",
    ])
    .current_dir(&fixture.root)
    .env("LH_API_KEY_MOCK", "fixture-key")
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
    apply_isolated_env_tokio(&mut cmd, &fixture.home);
    let mut seed = cmd.spawn().unwrap();
    server
        .wait_for_requests_async(2, Duration::from_secs(8))
        .await;
    seed.kill().await.unwrap();
    let _ = seed.wait().await;
}

async fn run_session_exec(
    fixture: &TestFixture,
    session_id: &str,
    prompt: &str,
) -> std::process::Output {
    let mut cmd = tokio::process::Command::new(lh_e2e::lh_bin());
    cmd.args([
        "exec",
        "--json",
        "--allow-mutations",
        "--session",
        session_id,
        prompt,
    ])
    .current_dir(&fixture.root)
    .stdin(Stdio::null());
    apply_isolated_env_tokio(&mut cmd, &fixture.home);
    cmd.output().await.unwrap()
}

async fn assert_conflicting_migration_is_refused(
    fixture: &TestFixture,
    session_db_path: &Path,
    session_id: &str,
) {
    execute_statements(
        session_db_path,
        &[
            "ALTER TABLE dynamic_workflow_run RENAME TO workflow_run",
            "ALTER TABLE dynamic_workflow_child RENAME TO workflow_child",
            "CREATE TABLE dynamic_workflow_child (sentinel TEXT)",
            "INSERT INTO dynamic_workflow_child VALUES ('do not overwrite')",
            "PRAGMA user_version = 1",
        ],
    )
    .await;
    let output = run_session_exec(fixture, session_id, "refuse conflicting migration").await;
    assert_ne!(output.status.code(), Some(0));
    assert_eq!(user_version(session_db_path).await, 1);
    assert_eq!(
        query_strings(
            session_db_path,
            "SELECT sentinel FROM dynamic_workflow_child"
        )
        .await,
        vec!["do not overwrite".to_owned()]
    );
    assert_eq!(
        query_count(
            session_db_path,
            "SELECT COUNT(*) FROM workflow_run WHERE run_id = 'wf-legacy-run'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn exec_v1_migration_preserves_schema_data_and_directories() {
    let fixture = TestFixture::new("v1-migration");
    fixture.suppress_official_extensions();
    let legacy_run_id = "research-1234567890-abcdef12";
    let passage_id = "p-deadbeef";
    let passage_text = "MIGRATION_PASSAGE_TEXT retained evidence";
    let server = build_v1_migration_server(legacy_run_id, passage_id);
    seed_and_interrupt_v1_fixture(&fixture, &server).await;

    let session_db_path = find_only_db(&fixture.sessions_dir(), "session");
    let session_id = session_db_path
        .file_stem()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let canonical_deep_dir = fixture.deep_research_dir();
    let original_deep_db = find_only_db(&canonical_deep_dir, "deep_research");
    seed_mock_auth_credential(&fixture).await;

    let project_db_path = fixture.project_config_db();
    let user_db_path = fixture.global_config_db();
    let auth_db_path = fixture.auth_db();
    downgrade_project_and_user_v1(&project_db_path, &user_db_path, &auth_db_path).await;
    downgrade_session_v1(&session_db_path).await;
    downgrade_deep_research_v1(
        &canonical_deep_dir,
        &original_deep_db,
        legacy_run_id,
        passage_id,
        passage_text,
    )
    .await;

    for _ in 0..2 {
        let output = run_session_exec(&fixture, &session_id, "verify the migrated state").await;
        assert_eq!(
            output.status.code(),
            Some(0),
            "stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let parsed: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(parsed["final_text"], "migration complete");
    }

    let migrated_deep_db = canonical_deep_dir.join(format!("{legacy_run_id}.db"));
    for path in [
        &project_db_path,
        &user_db_path,
        &auth_db_path,
        &session_db_path,
        &migrated_deep_db,
    ] {
        assert_eq!(
            user_version(path).await,
            4,
            "schema version for {}",
            path.display()
        );
    }
    assert_migrated_session(&session_db_path).await;
    assert_migrated_deep_research(&migrated_deep_db, legacy_run_id, passage_id).await;
    assert_migrated_project_user_and_auth(&project_db_path, &user_db_path, &auth_db_path).await;
    assert!(server.captured_requests().join("\n").contains(passage_text));
    assert_conflicting_migration_is_refused(&fixture, &session_db_path, &session_id).await;
}

#[tokio::test]
async fn exec_future_schema_version_is_refused() {
    let fixture = TestFixture::new("future-schema");
    fixture.suppress_official_extensions();
    fixture.configure_model("mock/m1").await;
    let project_db_path = fixture.project_config_db();
    execute_statements(&project_db_path, &["PRAGMA user_version = 5"]).await;
    let mut cmd = tokio::process::Command::new(lh_e2e::lh_bin());
    cmd.args(["exec", "--json", "must refuse future schema"])
        .current_dir(&fixture.root)
        .stdin(Stdio::null());
    apply_isolated_env_tokio(&mut cmd, &fixture.home);
    let output = cmd.output().await.unwrap();
    assert_ne!(output.status.code(), Some(0));
    let output_text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output_text.contains("uses schema version 5")
            && output_text.contains("supports up to version 4"),
        "future schema error: {output_text}"
    );
    assert_eq!(user_version(&project_db_path).await, 5);
}
