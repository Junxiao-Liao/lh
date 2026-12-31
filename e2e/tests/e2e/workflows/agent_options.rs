use lh_e2e::fixtures::query_strings;
use lh_e2e::mock_llm::{MockLlmServer, request_role_text};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::opened_session::{SESSION, in_opened_session, prepared_fixture, result_json, text};

const WITH_SCHEMA: &str = "
local schema = { type = 'object', required = { 'verdict' }, properties = { verdict = { type = 'string' } } }
return agent{prompt = 'judge the parser', schema = schema}";

const UNUSABLE_OPTIONS: &str = "
return {
  unknown = agent{prompt = 'look', agentType = 'general', modle = 'mock/m1'},
  broken = agent{prompt = 'look', schema = { type = 'objekt' }},
  text = agent{prompt = 'look', schema = 'verdict: string'},
  list = agent{prompt = 'look', schema = { 'verdict' }},
}";

fn schema() -> Value {
    json!({
        "type": "object", "required": ["verdict"],
        "properties": { "verdict": { "type": "string" } }
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_sees_the_schema_of_its_answer_and_keeps_the_digest_of_earlier_versions() {
    let server = MockLlmServer::start_texts(vec![text(r#"{"verdict":"fine"}"#)]);
    let fixture = prepared_fixture("workflow-schema-shown", &server.base_url());
    in_opened_session(&fixture, |session| async move {
        let outcome = session.run(WITH_SCHEMA, None).await;
        assert_eq!(result_json(&outcome), json!({ "verdict": "fine" }));
        let resumed = session.resume(&outcome.run_id, None).await;
        assert_eq!(result_json(&resumed), json!({ "verdict": "fine" }));
    })
    .await;
    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 1);
    let task = request_role_text(&requests[0], "user");
    assert!(task.contains("judge the parser"), "{task}");
    assert!(task.contains(&schema().to_string()), "{task}");

    let digest_of_earlier_versions = json!({
        "backend": "lh", "agent": "explore", "prompt": "judge the parser",
        "model": "mock/m1", "schema": schema(),
    });
    let expected = format!(
        "{:x}",
        Sha256::digest(digest_of_earlier_versions.to_string())
    );
    let stored = "SELECT prompt_digest FROM dynamic_workflow_child";
    assert_eq!(
        query_strings(&fixture.session_db(SESSION), stored).await,
        [expected]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn unusable_options_are_refused_before_an_agent_starts() {
    let server = MockLlmServer::start_texts(vec![text("not asked"); 4]);
    let fixture = prepared_fixture("workflow-unusable-options", &server.base_url());
    in_opened_session(&fixture, |session| async move {
        let refused = result_json(&session.run(UNUSABLE_OPTIONS, None).await);
        for (name, reason) in [
            (
                "unknown",
                "unknown agent options: agentType, modle; valid options are: agent, label, model, phase, prompt, schema",
            ),
            ("broken", "invalid output schema"),
            ("text", "schema must be a JSON Schema object"),
            ("list", "schema must be a JSON Schema object"),
        ] {
            assert_eq!(refused[name]["status"], "failed", "{name}: {refused}");
            let report = refused[name]["report"].as_str().unwrap_or_default();
            assert!(report.contains(reason), "{name}: {report}");
        }
    })
    .await;
    assert_eq!(server.request_count(), 0);
}
