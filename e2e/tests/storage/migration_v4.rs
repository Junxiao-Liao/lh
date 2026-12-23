use lh_e2e::fixtures::{TestFixture, execute_statements, query_i64s, query_strings, user_version};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::Value;

#[test]
fn v3_to_v4_migration_preserves_mcp_servers_and_grants_and_adds_v4_columns() {
    let fixture = TestFixture::new("v3-to-v4-migration");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "seed session".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "post v4 session".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let first = fixture.run_exec(&["--json", "seed session for v3 downgrade"]);
    let session_id = serde_json::from_slice::<Value>(&first.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let session_db = fixture.sessions_dir().join(format!("{session_id}.db"));
    let project_db = fixture.project_config_db();

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        execute_statements(
            &project_db,
            &[
                "INSERT INTO mcp_servers (name, transport, command, args_json, env_json, cwd, url, headers_json, enabled, idle_timeout_secs, description, updated_at_ms) VALUES ('kept-http', 'http', NULL, '[]', '{}', NULL, 'http://127.0.0.1:9/mcp', '{}', 1, 300, 'preserved', 1)",
                "INSERT INTO project_grant (kind, program, argument_prefix, path_scope, host, agent, model, revision, digest, created_at_ms) VALUES ('mcp-tool-call', 'kept-http', 'echo', NULL, NULL, NULL, NULL, NULL, NULL, 2)",
                "PRAGMA user_version = 3",
            ],
        )
        .await;
        execute_statements(
            &session_db,
            &[
                "CREATE TABLE child_run_v3 (child_id TEXT PRIMARY KEY, backend TEXT NOT NULL, agent TEXT NOT NULL, label TEXT NOT NULL, disposition TEXT NOT NULL, state TEXT NOT NULL, model TEXT NOT NULL, native_session_id TEXT, created_at_ms INTEGER NOT NULL, started_at_ms INTEGER, ended_at_ms INTEGER)",
                "INSERT INTO child_run_v3 VALUES ('legacy-child-1', 'lh', 'explore', 'old child', 'foreground', 'completed', 'mock/m1', NULL, 10, 11, 20)",
                "DROP TABLE child_run",
                "ALTER TABLE child_run_v3 RENAME TO child_run",
                "PRAGMA user_version = 3",
            ],
        )
        .await;
    });

    let second = fixture.run_exec(&["--json", "--session", &session_id, "upgrade to v4"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&second.stdout).unwrap()["final_text"],
        "post v4 session"
    );

    rt.block_on(async {
        assert_eq!(user_version(&project_db).await, 4);
        assert_eq!(user_version(&session_db).await, 4);
        assert_eq!(
            query_strings(&project_db, "SELECT name FROM mcp_servers").await,
            vec!["kept-http".to_owned()]
        );
        assert_eq!(
            query_strings(
                &project_db,
                "SELECT kind FROM project_grant WHERE program = 'kept-http'"
            )
            .await,
            vec!["mcp-tool-call".to_owned()]
        );
        let child_cols = query_strings(
            &session_db,
            "SELECT name FROM pragma_table_info('child_run')",
        )
        .await;
        for expected in ["attempt", "failure_reason", "resumable"] {
            assert!(
                child_cols.iter().any(|c| c == expected),
                "missing {expected}: {child_cols:?}"
            );
        }
        assert_eq!(
            query_i64s(
                &session_db,
                "SELECT resumable FROM child_run WHERE child_id = 'legacy-child-1'"
            )
            .await,
            vec![1]
        );
    });
}
