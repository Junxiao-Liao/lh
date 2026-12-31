use std::time::Duration;

use lh_core::api::dynamic_workflows::DynamicWorkflowRunState;
use lh_e2e::fixtures::{TestFixture, execute_statements, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::opened_session::{SESSION, in_opened_session, prepared_fixture, result_json, text};

const USUAL_LIMIT: usize = 8;

fn start_workflow(script: &str) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: "flow".to_owned(),
        name: "dynamic_workflow".to_owned(),
        args: json!({ "name": "flow", "script": script, "budget_tokens": 1000 }),
    }
}

fn count_in_parallel(agents: usize) -> String {
    format!(
        "phase('count')
        local thunks = {{}}
        for number = 1, {agents} do
          thunks[number] = function() return agent{{prompt = 'count', label = 'count ' .. number}} end
        end
        return parallel(thunks)"
    )
}

fn most_running_at_once(agents: &[Value]) -> usize {
    agents
        .iter()
        .scan(0_usize, |running, event| {
            *running = match event["state"].as_str() {
                Some("running") => *running + 1,
                Some("completed") => *running - 1,
                _ => *running,
            };
            Some(*running)
        })
        .max()
        .unwrap_or_default()
}

fn orders_in_state(agents: &[Value], state: &str) -> Vec<i64> {
    agents
        .iter()
        .filter(|event| event["state"] == state)
        .filter_map(|event| event["start_order"].as_i64())
        .collect()
}

fn allow_script(fixture: &TestFixture, script: &str) {
    let digest = format!("{:x}", Sha256::digest(script));
    let grant = format!(
        "INSERT INTO project_grant (kind, digest, created_at_ms) VALUES ('dynamic-workflow-script', '{digest}', 1)"
    );
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(execute_statements(&fixture.project_config_db(), &[&grant]));
}

#[test]
fn exec_reports_phases_and_agents_and_keeps_to_the_limit() {
    let script = count_in_parallel(5);
    let replies = std::iter::once(start_workflow(&script))
        .chain((0..5).map(|_| MockTurnReply::Text {
            text: "counted".to_owned(),
            delay_ms: 100,
        }))
        .chain([MockTurnReply::Text {
            text: "all counted".to_owned(),
            delay_ms: 0,
        }])
        .collect();
    let server = MockLlmServer::start_texts(replies);
    let fixture = prepared_fixture("workflow-limit", &server.base_url());
    fixture.configure_key("dynamic_workflows.max_concurrent_agents", "2");
    allow_script(&fixture, &script);
    let output = fixture.run_exec(&["--jsonl", "--allow-mutations", "count"]);
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    let events: Vec<Value> = printed
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|error| panic!("{error}: {line}")))
        .collect();
    let of_type = |name: &str| -> Vec<Value> {
        events
            .iter()
            .filter(|event| event["type"] == name)
            .cloned()
            .collect()
    };
    let agents = of_type("dynamic_workflow_agent");
    assert_eq!(most_running_at_once(&agents), 2, "{printed}");
    assert_eq!(orders_in_state(&agents, "queued"), [0, 1, 2, 3, 4]);
    assert_eq!(orders_in_state(&agents, "running"), [0, 1, 2, 3, 4]);
    let ended = agents
        .iter()
        .find(|event| event["start_order"] == 4 && event["state"] == "completed")
        .unwrap_or_else(|| panic!("{printed}"));
    assert_eq!(ended["label"], "count 5");
    assert_eq!(ended["phase"], "count");
    assert_eq!(ended["agent"], "explore");
    assert_eq!(ended["model"], "mock/m1");
    assert_eq!(ended["tokens"], 17);
    assert!(ended["child_id"].is_string(), "{ended}");

    let runs = of_type("dynamic_workflow");
    let shown: Vec<(&str, Option<&str>, i64)> = runs
        .iter()
        .map(|run| {
            (
                run["state"].as_str().unwrap_or_default(),
                run["phase"].as_str(),
                run["spent_tokens"].as_i64().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("running", None, 0),
            ("running", Some("count"), 0),
            ("completed", Some("count"), 85),
        ]
    );
    let position = |name: &str, state: &str| {
        events
            .iter()
            .position(|event| {
                event["type"] == name && (event["phase"] == "count") && event["state"] == state
            })
            .unwrap_or_else(|| panic!("{name} {state}: {printed}"))
    };
    assert!(
        position("dynamic_workflow", "running") < position("dynamic_workflow_agent", "queued"),
        "{printed}"
    );
    assert!(tool_output(&server, "flow").contains(" completed.\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_ends_running_and_waiting_agents() {
    let agents = USUAL_LIMIT + 4;
    let replies = std::iter::once(start_workflow(&count_in_parallel(agents)))
        .chain((0..agents).map(|_| MockTurnReply::Hold))
        .collect();
    let server = MockLlmServer::start_texts(replies);
    let fixture =
        tokio::task::block_in_place(|| prepared_fixture("workflow-cancel", &server.base_url()));
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    let prompt = json!({
        "sessionId": session_id,
        "prompt": [{ "type": "text", "text": "count" }]
    });
    let prompt_id = client.begin_call("session/prompt", prompt).await;
    server
        .wait_for_requests_async(1 + USUAL_LIMIT, Duration::from_secs(20))
        .await;
    let database = fixture.session_db(&session_id);
    let by_state =
        "SELECT state || ' ' || COUNT(*) FROM dynamic_workflow_child GROUP BY state ORDER BY state";
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(server.request_count(), 1 + USUAL_LIMIT);
    assert_eq!(
        query_strings(&database, by_state).await,
        ["queued 4", "running 8"]
    );
    client
        .notify("session/cancel", json!({ "sessionId": session_id }))
        .await;
    let ended = client
        .wait_response(prompt_id, Duration::from_secs(10), |_, _| json!({}))
        .await;
    assert_eq!(ended["result"]["stopReason"], "cancelled");
    assert_eq!(query_strings(&database, by_state).await, ["interrupted 12"]);
    assert_eq!(server.request_count(), 1 + USUAL_LIMIT);
}

const TWO_WITH_SCHEMA: &str = "
local schema = { type = 'object', required = { 'ok' } }
return parallel({
  function() return agent{prompt = 'look', label = 'first', schema = schema} end,
  function() return agent{prompt = 'look', label = 'second', schema = schema} end,
})";

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_repairs_its_reply_keeps_its_place() {
    let replies = ["not json", r#"{"ok":1}"#, r#"{"ok":2}"#];
    let server = MockLlmServer::start_texts(replies.into_iter().map(text).collect());
    let fixture = prepared_fixture("workflow-repair", &server.base_url());
    fixture.configure_key("dynamic_workflows.max_concurrent_agents", "1");
    in_opened_session(&fixture, |session| async move {
        let outcome = session.run(TWO_WITH_SCHEMA, None).await;
        assert_eq!(result_json(&outcome), json!([{ "ok": 1 }, { "ok": 2 }]));
        assert_eq!(
            session.events.lines(),
            [
                "first queued",
                "first running",
                "second queued",
                "first completed",
                "second running",
                "second completed",
                "run completed",
            ]
        );
        let details = session.details(&outcome.run_id).await;
        assert_eq!(details.phases[0].agents[0].summary.tokens, Some(34));
    })
    .await;
}

const ONE_MORE: &str = "
agent{prompt = 'look', label = 'first'}
return agent{prompt = 'look', label = 'one more'}";

const MOST_AGENTS: usize = 1000;

#[tokio::test(flavor = "multi_thread")]
async fn a_run_starts_no_more_agents_than_the_fixed_limit_even_when_it_is_resumed() {
    let server = MockLlmServer::start_texts(vec![text("one"), text("not asked")]);
    let fixture = prepared_fixture("workflow-most-agents", &server.base_url());
    let database = fixture.session_db(SESSION);
    in_opened_session(&fixture, |session| async move {
        let first = session
            .run("return agent{prompt = 'look', label = 'first'}", None)
            .await;
        assert_eq!(first.result.as_deref(), Some("one"));
        let earlier_agents = format!(
            "WITH RECURSIVE number(value) AS (SELECT 1 UNION ALL SELECT value + 1 FROM number WHERE value < {MOST_AGENTS} - 1)
            INSERT INTO dynamic_workflow_child (run_id, start_order, call_position, prompt_digest, child_session_id, agent, label, state, created_at_ms, started_at_ms, ended_at_ms)
            SELECT run_id, value, 'x' || value, 'other', 'c-earlier-' || value, agent, 'earlier', 'failed', created_at_ms, started_at_ms, ended_at_ms FROM dynamic_workflow_child, number"
        );
        let script = format!(
            "UPDATE dynamic_workflow_run SET script = '{}'",
            ONE_MORE.replace('\'', "''")
        );
        execute_statements(&database, &[&earlier_agents, &script]).await;
        let resumed = session.resume(&first.run_id, None).await;
        assert_eq!(resumed.state, DynamicWorkflowRunState::Failed);
        let reason = resumed.result.unwrap_or_default();
        assert!(reason.contains("at most 1000 agents"), "{reason}");
    })
    .await;
    assert_eq!(server.request_count(), 1);
}
