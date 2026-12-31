use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use lh_core::api::dynamic_workflows::{DynamicWorkflowRunId, DynamicWorkflowRunState};
use lh_e2e::fixtures::{MockWebBackendServer, WebReply};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

use super::opened_session::{
    OpenedSession, agent_states, in_opened_session, prepared_fixture, result_json, text,
};

const THREE_AGENTS: &str = "
phase('look')
return parallel({
  function() return agent{prompt = 'look', label = 'first'} end,
  function() return agent{prompt = 'look', label = 'second'} end,
  function() return agent{prompt = 'look', label = 'third'} end,
})";

const TWO_PHASES: &str = "
phase('look')
local looked = agent{prompt = 'look', label = 'first'}
phase('check')
return looked .. ' and ' .. agent{prompt = 'look', label = 'second'}";

const TWO_STAGES: &str = "
local function stage(name)
  return function(value) return agent{prompt = name .. ' ' .. value} end
end
local checked = pipeline({'slow', 'quick'}, { stage('look at'), stage('check') })
local last = agent{prompt = 'combine ' .. table.concat(checked, ' and ')}
return { checked = checked, last = last }";

pub(super) async fn only_run(session: &OpenedSession) -> DynamicWorkflowRunId {
    let runs = session.runner.dynamic_workflow_runs().await.unwrap();
    assert_eq!(runs.len(), 1, "{runs:?}");
    runs[0].run_id.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn one_running_and_one_waiting_agent_can_be_stopped() {
    let server = MockLlmServer::start_texts(vec![MockTurnReply::Hold, text("third answer")]);
    let fixture = prepared_fixture("workflow-stop-agent", &server.base_url());
    fixture.configure_key("dynamic_workflows.max_concurrent_agents", "1");
    in_opened_session(&fixture, |session| async move {
        let stopping = async {
            session.events.wait_for("first running").await;
            session.events.wait_for("third queued").await;
            server
                .wait_for_requests_async(1, Duration::from_secs(20))
                .await;
            let run_id = only_run(&session).await;
            assert!(session.runner.stop_dynamic_workflow_agent(&run_id, 1));
            session.events.wait_for("second stopped").await;
            assert!(session.runner.stop_dynamic_workflow_agent(&run_id, 0));
        };
        let (outcome, ()) = tokio::join!(session.run(THREE_AGENTS, None), stopping);
        assert_eq!(outcome.state, DynamicWorkflowRunState::Completed);
        let stopped =
            json!({ "failure": true, "status": "stopped", "report": "stopped by the user" });
        assert_eq!(
            result_json(&outcome),
            json!([stopped, stopped, "third answer"])
        );
        assert_eq!(
            session.events.lines(),
            [
                "phase look",
                "first queued",
                "first running",
                "second queued",
                "third queued",
                "second stopped",
                "first stopped",
                "third running",
                "third completed",
                "run completed",
            ]
        );
        let details = session.details(&outcome.run_id).await;
        assert_eq!(
            agent_states(&details),
            [
                "look/first stopped",
                "look/second stopped",
                "look/third completed"
            ]
        );
        let children: Vec<bool> = details.phases[0]
            .agents
            .iter()
            .map(|agent| agent.summary.child_session_id.is_some())
            .collect();
        assert_eq!(children, [true, false, true]);
        assert!(!session.runner.stop_dynamic_workflow(&outcome.run_id));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_run_can_be_resumed_without_repeating_finished_agents() {
    let server = MockLlmServer::start_texts(vec![text("one"), MockTurnReply::Hold, text("two")]);
    let fixture = prepared_fixture("workflow-stop-run", &server.base_url());
    in_opened_session(&fixture, |session| async move {
        let stopping = async {
            session.events.wait_for("second running").await;
            server
                .wait_for_requests_async(2, Duration::from_secs(20))
                .await;
            assert!(
                session
                    .runner
                    .stop_dynamic_workflow(&only_run(&session).await)
            );
        };
        let (stopped, ()) = tokio::join!(session.run(TWO_PHASES, None), stopping);
        assert_eq!(stopped.state, DynamicWorkflowRunState::Interrupted);
        assert_eq!(
            agent_states(&session.details(&stopped.run_id).await),
            ["look/first completed", "check/second interrupted"]
        );
        let resumed = session.resume(&stopped.run_id, None).await;
        assert_eq!(resumed.state, DynamicWorkflowRunState::Completed);
        assert_eq!(resumed.result.as_deref(), Some("one and two"));
        let details = session.details(&stopped.run_id).await;
        assert_eq!(
            agent_states(&details),
            ["look/first completed", "check/second completed"]
        );
        assert_eq!(details.overview.spent_tokens, 34);
        assert_eq!(server.request_count(), 3);
    })
    .await;
}

pub(super) fn last_user_text(request: &Value) -> String {
    request["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .rfind(|message| message["role"] == "user")
        .and_then(|message| message["content"].as_str())
        .unwrap_or_default()
        .to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resumed_run_finds_its_reports_whatever_order_agents_finished_in() {
    let combined_before = Arc::new(AtomicBool::new(false));
    let server = MockWebBackendServer::start(move |request| {
        let prompt = last_user_text(&request.json());
        if prompt.contains("look at slow") {
            std::thread::sleep(Duration::from_millis(400));
        }
        if prompt.contains("combine") && !combined_before.swap(true, Ordering::SeqCst) {
            return WebReply::json(400, &json!({ "error": { "message": "not now" } }));
        }
        let answer = format!("<{}>", prompt.trim());
        WebReply::json(
            200,
            &json!({ "choices": [{ "message": { "content": answer }, "finish_reason": "stop" }] }),
        )
    });
    let fixture = prepared_fixture("workflow-replay", &server.base_url());
    in_opened_session(&fixture, |session| async move {
        let first = session.run(TWO_STAGES, None).await;
        let failed = result_json(&first);
        assert_eq!(failed["last"]["status"], "failed", "{failed}");
        let asked = server.requests().len();
        let resumed = result_json(&session.resume(&first.run_id, None).await);
        assert_eq!(resumed["checked"], failed["checked"]);
        assert!(
            resumed["checked"][0].as_str().unwrap().contains("slow"),
            "{resumed}"
        );
        assert!(
            resumed["last"].as_str().unwrap().contains("combine"),
            "{resumed}"
        );
        let later: Vec<String> = server.requests()[asked..]
            .iter()
            .map(|request| last_user_text(&request.json()))
            .collect();
        assert_eq!(later.len(), 1, "{later:?}");
    })
    .await;
}
