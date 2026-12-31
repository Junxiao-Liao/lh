use std::{fs, time::Duration};

use lh_core::api::config::WriteScope;
use lh_e2e::acp_client::AcpClient;
use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::{Value, json};

const ROW: &str = "a row that is long enough to fill a report quickly";
const ROWS: usize = 3000;
const CHILDREN: usize = 12;

const SCRIPT: &str = "
local unknown_model = agent{prompt = 'look', model = 'nowhere/m1'}
local no_prompt = agent{label = 'nothing to do'}
local long = agent{prompt = 'long', schema = {
  type = 'object', properties = { rows = { type = 'array' } }, required = { 'rows' }
}}
local thunks = {}
for number = 1, 12 do
  thunks[number] = function() return agent{prompt = 'count ' .. number} end
end
local answers = parallel(thunks)
return {
  a_refused = { unknown_model, no_prompt },
  b_answers = answers,
  c_row_count = #long.rows,
  d_rows = long.rows
}";

fn text(text: impl Into<String>) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.into(),
        delay_ms: 0,
    }
}

fn start_workflow(script: &str) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: "flow".to_owned(),
        name: "dynamic_workflow".to_owned(),
        args: json!({ "name": "flow", "script": script }),
    }
}

async fn begin_prompt(fixture: &TestFixture, server: &MockLlmServer) -> (AcpClient, String, u64) {
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_scoped_async("approval.mode", "yolo", WriteScope::Project)
        .await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    let prompt = json!({
        "sessionId": session_id,
        "prompt": [{ "type": "text", "text": "run the workflow" }]
    });
    let prompt_id = client.begin_call("session/prompt", prompt).await;
    (client, session_id, prompt_id)
}

#[tokio::test]
async fn a_workflow_gets_whole_reports_and_refusals_and_saves_its_whole_result() {
    let fixture = TestFixture::new("workflow-results");
    let rows = json!({ "rows": vec![ROW; ROWS] }).to_string();
    let replies = [start_workflow(SCRIPT), text(rows)]
        .into_iter()
        .chain((0..CHILDREN).map(|_| text("counted")))
        .chain([text("done")])
        .collect();
    let server = MockLlmServer::start(replies, "ALLOW");
    let (mut client, _, prompt_id) = begin_prompt(&fixture, &server).await;
    let ended = client
        .wait_response(prompt_id, Duration::from_secs(20), |_, _| json!({}))
        .await;
    assert_eq!(ended["result"]["stopReason"], "end_turn");

    let shown = tool_output(&server, "flow");
    assert!(shown.contains(" completed.\n"), "{shown}");
    assert!(shown.len() < 60_000, "{}", shown.len());
    let (_, path) = shown.rsplit_once("Full output: ").unwrap();
    let path = path.lines().next().unwrap().trim_end_matches([']', '.']);
    let saved = fs::read_to_string(path).unwrap();
    let (notes, result) = saved.split_once("\n{").unwrap();
    assert!(notes.contains(" completed.\nfailed 2/15:\n- "), "{notes}");
    let result: Value = serde_json::from_str(&format!("{{{result}")).unwrap();
    assert_eq!(
        result["a_refused"],
        json!([
            {
                "failure": true, "status": "failed",
                "report": "model nowhere/m1: unknown provider nowhere"
            },
            {
                "failure": true, "status": "failed",
                "report": "agent requires a non-empty prompt"
            },
        ])
    );
    assert_eq!(result["b_answers"], json!(vec!["counted"; CHILDREN]));
    assert_eq!(result["c_row_count"], ROWS);
    assert_eq!(result["d_rows"], json!(vec![ROW; ROWS]));
}

#[tokio::test]
async fn cancelling_ends_a_workflow_that_only_computes() {
    let fixture = TestFixture::new("workflow-computes");
    let server = MockLlmServer::start(
        vec![start_workflow("while true do end"), text("not reached")],
        "ALLOW",
    );
    let (mut client, session_id, prompt_id) = begin_prompt(&fixture, &server).await;
    let database = fixture.sessions_dir().join(format!("{session_id}.db"));
    let states = "SELECT state FROM dynamic_workflow_run";
    while !database.exists() || query_strings(&database, states).await.is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    client
        .notify("session/cancel", json!({ "sessionId": session_id }))
        .await;
    let ended = client
        .wait_response(prompt_id, Duration::from_secs(5), |_, _| json!({}))
        .await;
    assert_eq!(ended["result"]["stopReason"], "cancelled");
    assert_eq!(query_strings(&database, states).await, ["interrupted"]);
}
