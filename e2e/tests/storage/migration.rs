use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use lh_e2e::fixtures::{
    TestFixture, apply_isolated_env_tokio, execute_statements, query_count, query_strings,
    recreate_table_with_legacy_variants, user_version,
};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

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

async fn downgrade_project_and_user_v1(
    project_db_path: &Path,
    user_db_path: &Path,
    auth_db_path: &Path,
) {
    recreate_table_with_legacy_variants(
        project_db_path,
        "project_grant",
        &[
            ("dynamic-workflow-script", "workflow-script"),
            ("dynamic-workflow-fanout", "workflow-fanout"),
        ],
    )
    .await;
    execute_statements(
        project_db_path,
        &[
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('research.default_depth', 'deep', 101)",
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('deep_research.default_depth', 'very_deep', 102)",
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('research.parallel', 'false', 103)",
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('approval.mode', 'yolo', 104)",
            "INSERT OR REPLACE INTO extension_trust (extension_name, source_hash, trusted_at_ms) VALUES ('workflow:flow', 'legacy-flow-hash', 111)",
            "INSERT OR REPLACE INTO extension_trust (extension_name, source_hash, trusted_at_ms) VALUES ('dynamic-workflow:flow', 'canonical-flow-hash', 112)",
            "INSERT OR REPLACE INTO extension_trust (extension_name, source_hash, trusted_at_ms) VALUES ('workflow:solo', 'legacy-solo-hash', 113)",
            "INSERT INTO project_grant (kind, program, argument_prefix, path_scope, host, agent, model, revision, digest, created_at_ms) VALUES ('workflow-script', NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'legacy-script-digest', 301)",
            "INSERT INTO project_grant (kind, program, argument_prefix, path_scope, host, agent, model, revision, digest, created_at_ms) VALUES ('workflow-fanout', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 302)",
            "DROP TABLE IF EXISTS extension_state",
            "DROP TABLE IF EXISTS mcp_servers",
            "PRAGMA user_version = 1",
        ],
    )
    .await;
    execute_statements(
        user_db_path,
        &[
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('research.search_tools', 'legacysearch', 201)",
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('deep_research.search_tools', 'canonicalsearch', 202)",
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('research.fetch_tools', 'legacyfetch', 203)",
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('debug_log.max_files', '7', 204)",
            "DROP TABLE IF EXISTS extension_state",
            "DROP TABLE IF EXISTS mcp_servers",
            "PRAGMA user_version = 1",
        ],
    )
    .await;
    execute_statements(auth_db_path, &["PRAGMA user_version = 1"]).await;
}

async fn downgrade_session_v1(session_db_path: &Path) {
    for table in ["request_usage", "session_grant", "approval_decision"] {
        let mut replacements = vec![
            ("dynamic-workflow-script", "workflow-script"),
            ("dynamic-workflow-fanout", "workflow-fanout"),
        ];
        if table == "request_usage" {
            replacements.push(("deep_research", "research"));
        }
        recreate_table_with_legacy_variants(session_db_path, table, &replacements).await;
    }
    execute_statements(
        session_db_path,
        &[
            "CREATE INDEX index_request_usage_by_kind ON request_usage(kind)",
            "CREATE INDEX index_approval_decision_by_call_entry ON approval_decision(call_entry)",
            "ALTER TABLE dynamic_workflow_run RENAME TO workflow_run",
            "ALTER TABLE dynamic_workflow_child RENAME TO workflow_child",
            "INSERT INTO workflow_run (run_id, name, origin, script, arguments, backend, budget_tokens, state, result, created_at_ms, ended_at_ms) VALUES ('wf-legacy-run', 'legacy-flow', 'model', 'return {}', '{}', NULL, NULL, 'completed', 'legacy workflow result', 401, 402)",
            "INSERT INTO workflow_child (run_id, start_order, prompt_digest, child_session_id, agent, label, report, created_at_ms) VALUES ('wf-legacy-run', 1, 'digest', 'child-legacy', 'explore', 'legacy child', 'legacy child report', 403)",
            "INSERT INTO request_usage (kind, model, leaf_ordinal, uncached_input, cache_read, cache_write, output, reasoning, duration_ms, created_at_ms) VALUES ('research', 'mock/m1', NULL, 1, NULL, NULL, 2, NULL, 3, 404)",
            "INSERT INTO session_grant (kind, program, argument_prefix, path_scope, host, agent, model, revision, digest, created_at_ms) VALUES ('workflow-script', NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'session-script-digest', 405)",
            "INSERT INTO approval_decision (call_entry, action_kind, resource, verdict, reason, outcome, grant_scope, created_at_ms) VALUES (1, 'workflow-script', 'legacy-flow', 'reviewer_allow', NULL, 'allowed', 'session', 406)",
        ],
    )
    .await;
    for index in query_strings(
        session_db_path,
        "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'workflow_run' AND name NOT LIKE 'sqlite_autoindex%'",
    )
    .await
    {
        execute_statements(session_db_path, &[&format!("DROP INDEX IF EXISTS \"{index}\"")]).await;
    }
    execute_statements(
        session_db_path,
        &[
            "CREATE INDEX index_workflow_run_by_state ON workflow_run(state)",
            "PRAGMA user_version = 1",
        ],
    )
    .await;
}

async fn downgrade_deep_research_v1(
    canonical_deep_dir: &Path,
    original_deep_db: &Path,
    legacy_run_id: &str,
    passage_id: &str,
    passage_text: &str,
) {
    let canonical_passage_dir = canonical_deep_dir.join(legacy_run_id).join("passages");
    fs::create_dir_all(&canonical_passage_dir).unwrap();
    fs::write(
        canonical_passage_dir.join(format!("{passage_id}.txt")),
        passage_text,
    )
    .unwrap();
    execute_statements(
        original_deep_db,
        &[
            &format!(
                "UPDATE deep_research_run SET run_id = '{legacy_run_id}', state = 'interrupted', stop_reason = 'interrupted', ended_at_ms = 500"
            ),
            "ALTER TABLE deep_research_run RENAME TO research_run",
            "ALTER TABLE deep_research_outline_section RENAME TO research_outline_section",
            "ALTER TABLE deep_research_gap RENAME TO research_gap",
            "ALTER TABLE deep_research_source RENAME TO research_source",
            "ALTER TABLE deep_research_passage RENAME TO research_passage",
            "ALTER TABLE deep_research_step RENAME TO research_step",
            "ALTER TABLE deep_research_verification RENAME TO research_verification",
            "ALTER TABLE deep_research_verification_citation RENAME TO research_verification_citation",
        ],
    )
    .await;
    for (table, index) in [
        (
            "research_passage",
            "index_research_passage_by_canonical_locator ON research_passage(canonical_locator)",
        ),
        (
            "research_verification",
            "index_research_verification_by_pass_number ON research_verification(pass_number)",
        ),
    ] {
        for existing in query_strings(
            original_deep_db,
            &format!(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = '{table}' AND name NOT LIKE 'sqlite_autoindex%'"
            ),
        )
        .await
        {
            execute_statements(original_deep_db, &[&format!("DROP INDEX IF EXISTS \"{existing}\"")])
                .await;
        }
        execute_statements(original_deep_db, &[&format!("CREATE INDEX {index}")]).await;
    }
    execute_statements(
        original_deep_db,
        &[
            "INSERT INTO research_passage (passage_id, canonical_locator, excerpt_span, byte_len, file_rel_path, created_at_ms) VALUES ('p-deadbeef', 'https://example.test/evidence', 'lines 1-1', 42, '.agents/research/research-1234567890-abcdef12/passages/p-deadbeef.txt', 501)",
            "INSERT INTO research_verification (pass_number, section_heading, claim_text, verdict, rationale) VALUES (1, 'Evidence', 'legacy claim', 'supported', 'legacy rationale')",
            "PRAGMA user_version = 1",
        ],
    )
    .await;
    let renamed_deep_db = canonical_deep_dir.join(format!("{legacy_run_id}.db"));
    if original_deep_db != renamed_deep_db {
        fs::rename(original_deep_db, &renamed_deep_db).unwrap();
        for suffix in ["-wal", "-shm"] {
            let mut src = original_deep_db.as_os_str().to_os_string();
            src.push(suffix);
            let src = PathBuf::from(src);
            if src.exists() {
                let mut dst = renamed_deep_db.as_os_str().to_os_string();
                dst.push(suffix);
                fs::rename(src, PathBuf::from(dst)).unwrap();
            }
        }
    }
}

async fn assert_migrated_session_and_deep_research(
    session_db_path: &Path,
    migrated_deep_db: &Path,
    legacy_run_id: &str,
    passage_id: &str,
) {
    let session_tables = query_strings(
        session_db_path,
        "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
    )
    .await;
    assert!(
        session_tables
            .iter()
            .any(|name| name == "dynamic_workflow_run")
    );
    assert!(
        session_tables
            .iter()
            .any(|name| name == "dynamic_workflow_child")
    );
    assert!(!session_tables.iter().any(|name| name == "workflow_run"));
    assert!(!session_tables.iter().any(|name| name == "workflow_child"));
    assert_eq!(
        query_strings(
            session_db_path,
            "SELECT run_id || '|' || name || '|' || state || '|' || result FROM dynamic_workflow_run",
        )
        .await,
        vec!["wf-legacy-run|legacy-flow|completed|legacy workflow result".to_owned()]
    );
    assert_eq!(
        query_strings(
            session_db_path,
            "SELECT run_id || '|' || child_session_id || '|' || report FROM dynamic_workflow_child",
        )
        .await,
        vec!["wf-legacy-run|child-legacy|legacy child report".to_owned()]
    );
    assert_eq!(
        query_strings(
            session_db_path,
            "SELECT kind FROM request_usage WHERE created_at_ms = 404"
        )
        .await,
        vec!["deep_research".to_owned()]
    );
    assert_eq!(
        query_strings(
            session_db_path,
            "SELECT kind FROM session_grant WHERE digest = 'session-script-digest'",
        )
        .await,
        vec!["dynamic-workflow-script".to_owned()]
    );
    assert_eq!(
        query_strings(
            session_db_path,
            "SELECT action_kind FROM approval_decision WHERE resource = 'legacy-flow'",
        )
        .await,
        vec!["dynamic-workflow-script".to_owned()]
    );
    let child_columns = query_strings(
        session_db_path,
        "SELECT name FROM pragma_table_info('child_run')",
    )
    .await;
    for expected in ["attempt", "failure_reason", "resumable"] {
        assert!(
            child_columns.iter().any(|col| col == expected),
            "missing v4 child_run column {expected}: {child_columns:?}"
        );
    }
    let session_indexes = query_strings(
        session_db_path,
        "SELECT name FROM sqlite_master WHERE type = 'index' ORDER BY name",
    )
    .await;
    assert!(
        session_indexes
            .iter()
            .any(|name| name == "index_dynamic_workflow_run_by_state")
    );
    assert!(
        !session_indexes
            .iter()
            .any(|name| name == "index_workflow_run_by_state")
    );

    let deep_tables = query_strings(
        migrated_deep_db,
        "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
    )
    .await;
    for table in [
        "deep_research_run",
        "deep_research_outline_section",
        "deep_research_gap",
        "deep_research_source",
        "deep_research_passage",
        "deep_research_step",
        "deep_research_verification",
        "deep_research_verification_citation",
    ] {
        assert!(
            deep_tables.iter().any(|name| name == table),
            "missing {table}: {deep_tables:?}"
        );
    }
    assert_eq!(
        query_strings(
            migrated_deep_db,
            "SELECT file_rel_path FROM deep_research_passage WHERE passage_id = 'p-deadbeef'",
        )
        .await,
        vec![format!(
            "deep_research/{legacy_run_id}/passages/{passage_id}.txt"
        )]
    );
    let deep_columns = query_strings(
        migrated_deep_db,
        "SELECT name FROM pragma_table_info('deep_research_run')",
    )
    .await;
    assert!(
        deep_columns.iter().any(|col| col == "failure_reason"),
        "missing v4 deep_research_run.failure_reason: {deep_columns:?}"
    );
}

async fn assert_migrated_project_user_and_auth(
    project_db_path: &Path,
    user_db_path: &Path,
    auth_db_path: &Path,
) {
    for db in [project_db_path, user_db_path] {
        let tables = query_strings(db, "SELECT name FROM sqlite_master WHERE type = 'table'").await;
        assert!(
            tables.iter().any(|name| name == "extension_state"),
            "missing extension_state in {}",
            db.display()
        );
        assert!(
            tables.iter().any(|name| name == "mcp_servers"),
            "missing mcp_servers in {}",
            db.display()
        );
    }
    let project_rows = query_strings(
        project_db_path,
        "SELECT key || '=' || value || '@' || updated_at_ms FROM configuration ORDER BY key",
    )
    .await;
    assert!(
        project_rows
            .iter()
            .any(|row| row == "deep_research.default_depth=very_deep@102")
    );
    assert!(
        project_rows
            .iter()
            .any(|row| row == "deep_research.parallel=false@103")
    );
    assert!(
        project_rows
            .iter()
            .any(|row| row == "approval.mode=yolo@104")
    );
    assert_eq!(
        query_count(
            project_db_path,
            "SELECT COUNT(*) FROM configuration WHERE substr(key, 1, 9) = 'research.'"
        )
        .await,
        0
    );
    let user_rows = query_strings(
        user_db_path,
        "SELECT key || '=' || value || '@' || updated_at_ms FROM configuration ORDER BY key",
    )
    .await;
    assert!(
        user_rows
            .iter()
            .any(|row| row == "deep_research.search_tools=canonicalsearch@202")
    );
    assert!(
        user_rows
            .iter()
            .any(|row| row == "deep_research.fetch_tools=legacyfetch@203")
    );
    assert!(
        user_rows
            .iter()
            .any(|row| row == "debug_log.max_files=7@204")
    );
    let grant_rows = query_strings(
        project_db_path,
        "SELECT kind || ':' || COALESCE(digest, '-') FROM project_grant ORDER BY created_at_ms",
    )
    .await;
    assert!(
        grant_rows
            .iter()
            .any(|row| row == "dynamic-workflow-script:legacy-script-digest")
    );
    assert!(
        grant_rows
            .iter()
            .any(|row| row == "dynamic-workflow-fanout:-")
    );
    let trust_rows = query_strings(
        project_db_path,
        "SELECT extension_name || '=' || source_hash FROM extension_trust ORDER BY extension_name",
    )
    .await;
    assert!(
        trust_rows
            .iter()
            .any(|row| row == "dynamic-workflow:flow=canonical-flow-hash")
    );
    assert!(
        trust_rows
            .iter()
            .any(|row| row == "dynamic-workflow:solo=legacy-solo-hash")
    );
    assert!(!trust_rows.iter().any(|row| row.starts_with("workflow:")));
    assert_eq!(
        query_strings(
            auth_db_path,
            "SELECT api_key FROM credential WHERE provider_id = 'mock' AND auth_method = 'api-key'",
        )
        .await,
        vec!["fixture-key".to_owned()]
    );
}

#[tokio::test]
async fn exec_v1_migration_preserves_schema_data_and_directories() {
    let fixture = TestFixture::new("v1-migration");
    fixture.suppress_official_extensions();
    let legacy_run_id = "research-1234567890-abcdef12";
    let passage_id = "p-deadbeef";
    let passage_text = "MIGRATION_PASSAGE_TEXT retained evidence";
    let server = MockLlmServer::start(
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
    );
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
        let mut run = tokio::process::Command::new(lh_e2e::lh_bin());
        run.args([
            "exec",
            "--json",
            "--allow-mutations",
            "--session",
            &session_id,
            "verify the migrated state",
        ])
        .current_dir(&fixture.root)
        .stdin(Stdio::null());
        apply_isolated_env_tokio(&mut run, &fixture.home);
        let output = run.output().await.unwrap();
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
    assert_migrated_session_and_deep_research(
        &session_db_path,
        &migrated_deep_db,
        legacy_run_id,
        passage_id,
    )
    .await;
    assert_migrated_project_user_and_auth(&project_db_path, &user_db_path, &auth_db_path).await;
    assert!(server.captured_requests().join("\n").contains(passage_text));

    execute_statements(
        &session_db_path,
        &[
            "ALTER TABLE dynamic_workflow_run RENAME TO workflow_run",
            "ALTER TABLE dynamic_workflow_child RENAME TO workflow_child",
            "CREATE TABLE dynamic_workflow_child (sentinel TEXT)",
            "INSERT INTO dynamic_workflow_child VALUES ('do not overwrite')",
            "PRAGMA user_version = 1",
        ],
    )
    .await;
    let mut conflict = tokio::process::Command::new(lh_e2e::lh_bin());
    conflict
        .args([
            "exec",
            "--json",
            "--allow-mutations",
            "--session",
            &session_id,
            "refuse conflicting migration",
        ])
        .current_dir(&fixture.root)
        .stdin(Stdio::null());
    apply_isolated_env_tokio(&mut conflict, &fixture.home);
    let output = conflict.output().await.unwrap();
    assert_ne!(output.status.code(), Some(0));
    assert_eq!(user_version(&session_db_path).await, 1);
    assert_eq!(
        query_strings(
            &session_db_path,
            "SELECT sentinel FROM dynamic_workflow_child"
        )
        .await,
        vec!["do not overwrite".to_owned()]
    );
    assert_eq!(
        query_count(
            &session_db_path,
            "SELECT COUNT(*) FROM workflow_run WHERE run_id = 'wf-legacy-run'"
        )
        .await,
        1
    );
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
