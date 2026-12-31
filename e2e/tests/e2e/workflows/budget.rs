use lh_e2e::mock_llm::MockLlmServer;
use serde_json::json;

use super::opened_session::{agent_states, in_opened_session, prepared_fixture, result_json, text};

const TOKENS_OF_ONE_REPLY: u64 = 17;

const SCRIPT: &str = "
local answers = {}
for number = 1, 5 do
  local answer = agent{prompt = 'look', label = 'look ' .. number}
  answers[number] = type(answer) == 'table' and answer.status or answer
end
return { answers = answers, spent = budget().spent, remaining = budget().remaining }";

const PARALLEL_SCRIPT: &str = "
local answers = parallel({
  function() return agent{prompt = 'look', label = 'first'} end,
  function() return agent{prompt = 'look', label = 'second'} end,
})
return { answers = answers, late = agent{prompt = 'look', label = 'late'} }";

#[tokio::test(flavor = "multi_thread")]
async fn a_spent_budget_starts_no_agent_and_a_resumed_run_counts_what_was_spent() {
    let replies = ["one", "two", "three", "four", "not reached"];
    let server = MockLlmServer::start_texts(replies.into_iter().map(text).collect());
    let fixture = prepared_fixture("workflow-budget", &server.base_url());
    in_opened_session(&fixture, |session| async move {
        let first = session.run(SCRIPT, Some(TOKENS_OF_ONE_REPLY * 2 + 1)).await;
        assert_eq!(
            result_json(&first),
            json!({
                "answers": ["one", "two", "three", "budget_spent", "budget_spent"],
                "spent": TOKENS_OF_ONE_REPLY * 3, "remaining": 0
            })
        );
        let events = session.events.lines();
        assert!(!events.contains(&"look 4 running".to_owned()), "{events:?}");
        assert!(
            events.contains(&"look 4 budget_spent".to_owned()),
            "{events:?}"
        );
        let resumed = session
            .resume(&first.run_id, Some(TOKENS_OF_ONE_REPLY * 4))
            .await;
        assert_eq!(
            result_json(&resumed),
            json!({
                "answers": ["one", "two", "three", "four", "budget_spent"],
                "spent": TOKENS_OF_ONE_REPLY * 4, "remaining": 0
            })
        );
        let details = session.details(&first.run_id).await;
        assert_eq!(details.overview.spent_tokens, TOKENS_OF_ONE_REPLY * 4);
        assert_eq!(details.overview.agents, 5);
        assert_eq!(
            agent_states(&details),
            [
                "-/look 1 completed",
                "-/look 2 completed",
                "-/look 3 completed",
                "-/look 4 completed",
                "-/look 5 budget_spent",
            ]
        );
    })
    .await;
    assert_eq!(server.request_count(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_that_already_run_finish_after_the_budget_is_spent() {
    let server = MockLlmServer::start_texts(vec![text("done"), text("done"), text("not reached")]);
    let fixture = prepared_fixture("workflow-budget-parallel", &server.base_url());
    in_opened_session(&fixture, |session| async move {
        let outcome = session.run(PARALLEL_SCRIPT, Some(1)).await;
        assert_eq!(
            result_json(&outcome),
            json!({
                "answers": ["done", "done"],
                "late": {
                    "failure": true, "status": "budget_spent",
                    "report": "token budget spent: 34 of 1"
                }
            })
        );
    })
    .await;
    assert_eq!(server.request_count(), 2);
}
