use lh_e2e::fixtures::{execute_statements, query_strings, user_version};
use lh_e2e::mock_llm::MockLlmServer;

use super::opened_session::{SESSION, agent_states, in_opened_session, prepared_fixture, text};

const SCRIPT: &str = "
phase('look')
local first = agent{prompt = 'look', label = 'first'}
return first .. ' and ' .. agent{prompt = 'look', label = 'second'}";

const COLUMNS_ADDED_LATER: [&str; 7] = [
    "call_position",
    "phase",
    "model",
    "state",
    "tokens",
    "started_at_ms",
    "ended_at_ms",
];

#[tokio::test(flavor = "multi_thread")]
async fn a_run_saved_by_an_older_version_can_be_read_and_resumed() {
    let server = MockLlmServer::start_texts(vec![text("one"), text("two"), text("new two")]);
    let fixture = prepared_fixture("workflow-older-database", &server.base_url());
    in_opened_session(&fixture, |session| async move {
        let outcome = session.run(SCRIPT, None).await;
        assert_eq!(outcome.result.as_deref(), Some("one and two"));
    })
    .await;
    let database = fixture.session_db(SESSION);
    let statements: Vec<String> = COLUMNS_ADDED_LATER
        .iter()
        .map(|column| format!("ALTER TABLE dynamic_workflow_child DROP COLUMN {column}"))
        .chain([
            "UPDATE dynamic_workflow_child SET report = NULL WHERE label = 'second'".to_owned(),
            "UPDATE child_run SET state = 'interrupted' WHERE label = 'second'".to_owned(),
            "UPDATE dynamic_workflow_run SET state = 'interrupted', result = NULL".to_owned(),
            "ALTER TABLE dynamic_workflow_run DROP COLUMN script_changed_at_ms".to_owned(),
            "ALTER TABLE session_goal DROP COLUMN stated_max_turns".to_owned(),
            "ALTER TABLE session_goal DROP COLUMN max_tokens".to_owned(),
            "ALTER TABLE session_goal DROP COLUMN used_tokens".to_owned(),
            "ALTER TABLE session_goal DROP COLUMN tokens_counted_since_ms".to_owned(),
            "PRAGMA user_version = 5".to_owned(),
        ])
        .collect();
    let statements: Vec<&str> = statements.iter().map(String::as_str).collect();
    execute_statements(&database, &statements).await;

    in_opened_session(&fixture, |session| async move {
        let runs = session.runner.dynamic_workflow_runs().await.unwrap();
        let run_id = runs[0].run_id.clone();
        let details = session.details(&run_id).await;
        assert_eq!(
            agent_states(&details),
            ["-/first completed", "-/second interrupted"]
        );
        let first = &details.phases[0].agents[0];
        assert_eq!(first.summary.model.as_deref(), Some("mock/m1"));
        assert_eq!(first.report.as_deref(), Some("one"));
        assert!(first.ended_at.is_some(), "{first:?}");
        let resumed = session.resume(&run_id, None).await;
        assert_eq!(resumed.result.as_deref(), Some("one and new two"));
        let details = session.details(&run_id).await;
        assert_eq!(details.overview.spent_tokens, 51);
    })
    .await;
    assert_eq!(user_version(&database).await, 7);
    assert_eq!(
        query_strings(&database, "SELECT state FROM dynamic_workflow_run").await,
        ["completed"]
    );
    assert_eq!(server.request_count(), 3);
}
