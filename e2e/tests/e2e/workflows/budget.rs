use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use lh_e2e::fixtures::{MockWebBackendServer, WebReply};
use lh_e2e::mock_llm::MockLlmServer;
use serde_json::{Value, json};

use super::{
    opened_session::{agent_states, in_opened_session, prepared_fixture, result_json, text},
    stop_and_resume::{last_user_text, only_run},
};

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

const THREE_AT_A_LIMIT_OF_TWO: &str = "
local answers = parallel({
  function() return agent{prompt = 'long work', label = 'long'} end,
  function() return agent{prompt = 'short work', label = 'short'} end,
  function() return agent{prompt = 'late work', label = 'late'}.status end,
})
return { answers = answers, spent = budget().spent }";
const TOKENS_OF_LONG_WORK: u64 = 100;

fn wait_until(flag: &AtomicBool) {
    for _ in 0..1000 {
        if flag.load(Ordering::SeqCst) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn reply(message: &Value, tokens: u64) -> WebReply {
    WebReply::json(
        200,
        &json!({
            "choices": [{ "message": message, "finish_reason": "stop" }],
            "usage": { "prompt_tokens": tokens - 1, "completion_tokens": 1 }
        }),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn what_running_agents_have_spent_counts_before_they_end() {
    let long_goes_on = Arc::new(AtomicBool::new(false));
    let long_may_end = Arc::new(AtomicBool::new(false));
    let (goes_on, may_end) = (Arc::clone(&long_goes_on), Arc::clone(&long_may_end));
    let server = MockWebBackendServer::start(move |request| {
        let request = request.json();
        let prompt = last_user_text(&request);
        if !prompt.contains("long") {
            wait_until(&goes_on);
            return reply(&json!({ "content": "short report" }), 1 + 1);
        }
        let has_read = request["messages"]
            .as_array()
            .is_some_and(|messages| messages.iter().any(|message| message["role"] == "tool"));
        if has_read {
            goes_on.store(true, Ordering::SeqCst);
            wait_until(&may_end);
            return reply(&json!({ "content": "long report" }), TOKENS_OF_LONG_WORK);
        }
        let read = json!({
            "id": "read", "type": "function",
            "function": { "name": "bash", "arguments": "{\"command\":\"ls\"}" }
        });
        reply(&json!({ "tool_calls": [read] }), TOKENS_OF_LONG_WORK)
    });
    let fixture = prepared_fixture("workflow-budget-running", &server.base_url());
    fixture.configure_key("dynamic_workflows.max_concurrent_agents", "2");
    in_opened_session(&fixture, |session| async move {
        let watching = async {
            session.events.wait_for("late budget_spent").await;
            let details = session.details(&only_run(&session).await).await;
            assert_eq!(details.overview.spent_tokens, TOKENS_OF_LONG_WORK + 2);
            assert_eq!(
                agent_states(&details),
                ["-/long running", "-/short completed", "-/late budget_spent"]
            );
            long_may_end.store(true, Ordering::SeqCst);
        };
        let (outcome, ()) = tokio::join!(
            session.run(THREE_AT_A_LIMIT_OF_TWO, Some(TOKENS_OF_LONG_WORK)),
            watching
        );
        let spent = TOKENS_OF_LONG_WORK * 2 + 2;
        assert_eq!(
            result_json(&outcome),
            json!({ "answers": ["long report", "short report", "budget_spent"], "spent": spent })
        );
        let resumed = session.resume(&outcome.run_id, None).await;
        assert_eq!(result_json(&resumed)["spent"], spent);
        let details = session.details(&outcome.run_id).await;
        assert_eq!(details.overview.spent_tokens, spent);
    })
    .await;
    assert_eq!(server.requests().len(), 3);
}
