use std::{
    fs,
    path::{Path, PathBuf},
};

use lh_e2e::fixtures::{
    execute_statements, query_count, query_strings, recreate_table_with_legacy_variants,
};

pub(super) async fn downgrade_project_and_user_v1(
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

pub(super) async fn downgrade_session_v1(session_db_path: &Path) {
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
        execute_statements(
            session_db_path,
            &[&format!("DROP INDEX IF EXISTS \"{index}\"")],
        )
        .await;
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

pub(super) async fn downgrade_deep_research_v1(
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
            execute_statements(
                original_deep_db,
                &[&format!("DROP INDEX IF EXISTS \"{existing}\"")],
            )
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

fn assert_contains_all(rows: &[String], expected: &[&str], label: &str) {
    for needle in expected {
        assert!(
            rows.iter().any(|row| row == needle),
            "missing {needle} in {label}: {rows:?}"
        );
    }
}

pub(super) async fn assert_migrated_session(session_db_path: &Path) {
    let session_tables = query_strings(
        session_db_path,
        "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
    )
    .await;
    assert_contains_all(
        &session_tables,
        &["dynamic_workflow_run", "dynamic_workflow_child"],
        "session tables",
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
    for (sql, expected) in [
        (
            "SELECT kind FROM request_usage WHERE created_at_ms = 404",
            "deep_research",
        ),
        (
            "SELECT kind FROM session_grant WHERE digest = 'session-script-digest'",
            "dynamic-workflow-script",
        ),
        (
            "SELECT action_kind FROM approval_decision WHERE resource = 'legacy-flow'",
            "dynamic-workflow-script",
        ),
    ] {
        assert_eq!(
            query_strings(session_db_path, sql).await,
            vec![expected.to_owned()]
        );
    }
    let child_columns = query_strings(
        session_db_path,
        "SELECT name FROM pragma_table_info('child_run')",
    )
    .await;
    assert_contains_all(
        &child_columns,
        &["attempt", "failure_reason", "resumable"],
        "v4 child_run columns",
    );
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
}

pub(super) async fn assert_migrated_deep_research(
    migrated_deep_db: &Path,
    legacy_run_id: &str,
    passage_id: &str,
) {
    let deep_tables = query_strings(
        migrated_deep_db,
        "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
    )
    .await;
    assert_contains_all(
        &deep_tables,
        &[
            "deep_research_run",
            "deep_research_outline_section",
            "deep_research_gap",
            "deep_research_source",
            "deep_research_passage",
            "deep_research_step",
            "deep_research_verification",
            "deep_research_verification_citation",
        ],
        "deep_research tables",
    );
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
    assert_contains_all(
        &deep_columns,
        &["failure_reason"],
        "v4 deep_research_run columns",
    );
}

pub(super) async fn assert_migrated_project_user_and_auth(
    project_db_path: &Path,
    user_db_path: &Path,
    auth_db_path: &Path,
) {
    for db in [project_db_path, user_db_path] {
        let tables = query_strings(db, "SELECT name FROM sqlite_master WHERE type = 'table'").await;
        assert_contains_all(
            &tables,
            &["extension_state", "mcp_servers"],
            "config tables",
        );
    }
    let project_rows = query_strings(
        project_db_path,
        "SELECT key || '=' || value || '@' || updated_at_ms FROM configuration ORDER BY key",
    )
    .await;
    assert_contains_all(
        &project_rows,
        &[
            "deep_research.default_depth=very_deep@102",
            "deep_research.parallel=false@103",
            "approval.mode=yolo@104",
        ],
        "project configuration",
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
    assert_contains_all(
        &user_rows,
        &[
            "deep_research.search_tools=canonicalsearch@202",
            "deep_research.fetch_tools=legacyfetch@203",
            "debug_log.max_files=7@204",
        ],
        "user configuration",
    );
    let grant_rows = query_strings(
        project_db_path,
        "SELECT kind || ':' || COALESCE(digest, '-') FROM project_grant ORDER BY created_at_ms",
    )
    .await;
    assert_contains_all(
        &grant_rows,
        &[
            "dynamic-workflow-script:legacy-script-digest",
            "dynamic-workflow-fanout:-",
        ],
        "project grants",
    );
    let trust_rows = query_strings(
        project_db_path,
        "SELECT extension_name || '=' || source_hash FROM extension_trust ORDER BY extension_name",
    )
    .await;
    assert_contains_all(
        &trust_rows,
        &[
            "dynamic-workflow:flow=canonical-flow-hash",
            "dynamic-workflow:solo=legacy-solo-hash",
        ],
        "extension trust",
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
