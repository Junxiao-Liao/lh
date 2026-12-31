use std::path::Path;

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
            "ALTER TABLE workflow_child DROP COLUMN call_position",
            "ALTER TABLE workflow_child DROP COLUMN phase",
            "ALTER TABLE workflow_child DROP COLUMN model",
            "ALTER TABLE workflow_child DROP COLUMN state",
            "ALTER TABLE workflow_child DROP COLUMN tokens",
            "ALTER TABLE workflow_child DROP COLUMN started_at_ms",
            "ALTER TABLE workflow_child DROP COLUMN ended_at_ms",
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
            "SELECT run_id || '|' || child_session_id || '|' || report || '|' || state FROM dynamic_workflow_child",
        )
        .await,
        vec!["wf-legacy-run|child-legacy|legacy child report|completed".to_owned()]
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
