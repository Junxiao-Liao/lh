use std::{
    fs,
    time::{Duration, Instant},
};

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::process::sample_process_resources;
use serde_json::{Value, json};

use super::{assert_successful_json, configure_mock, exec_command, run_exec_command};

#[test]
fn stress_large_tool_output_spools_without_backpressure_deadlock() {
    let fixture = TestFixture::new("large-output-backpressure");
    let command = if cfg!(windows) {
        "1..2200 | ForEach-Object { \"line-$($_)-abcdefghijklmnopqrstuvwxyz\" }"
    } else {
        "seq -f 'line-%g-abcdefghijklmnopqrstuvwxyz' 1 2200"
    };
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "large_output".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": command, "timeout": 10 }),
            },
            MockTurnReply::Text {
                text: "large output complete".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    configure_mock(&fixture, &server);
    let output = run_exec_command(exec_command(&fixture, "wal", "stream large bash output"));
    let json = assert_successful_json(&output);
    assert_eq!(json["status"], "completed", "large output json: {json}");
    let session = json["session_id"].as_str().unwrap();
    let output_dir = fixture.session_output_dir(session);
    let output_files = fs::read_dir(&output_dir)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", output_dir.display()))
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert!(
        output_files
            .iter()
            .any(|name| name.ends_with(".out") || name.ends_with(".log")),
        "large bash output should spill to a bounded output file: {output_files:?}"
    );
    let bodies = server.recorded_requests();
    assert!(
        bodies.iter().any(|body| {
            body.contains("line-2199-abcdefghijklmnopqrstuvwxyz")
                || body.contains("output file")
                || body.contains("omitted")
        }),
        "follow-up request records bounded large-output handling: {bodies:?}"
    );
}

#[tokio::test]
async fn stress_deep_research_scout_saturation_cancels_without_leaking_turn() {
    let fixture = TestFixture::new("deep-research-scout-cancel");
    fixture.suppress_official_extensions();
    let question =
        "saturate parallel scouts before cancellation: literal {{depth}} and {{context_block}}";
    let plan = json!({
        "outline": ["scope"],
        "gaps": [
            { "id": "gap-one", "description": "first evidence gap", "priority": 1 },
            { "id": "gap-two", "description": "second evidence gap", "priority": 1 },
            { "id": "gap-three", "description": "third evidence gap", "priority": 2 }
        ]
    })
    .to_string();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "research_saturation".to_owned(),
                name: "deep_research".to_owned(),
                args: json!({
                    "action": "run",
                    "question": question,
                    "depth": "quick",
                    "parallel": true,
                    "search_tools": [],
                    "fetch_tools": []
                }),
            },
            MockTurnReply::Text {
                text: plan,
                delay_ms: 0,
            },
            MockTurnReply::Hold,
            MockTurnReply::Hold,
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_scoped_async("approval.mode", "yolo", WriteScope::Project)
        .await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    let prompt = client
        .begin_call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "start saturated deep research" }]
            }),
        )
        .await;
    server
        .wait_for_requests_async(4, Duration::from_secs(8))
        .await;
    let requests = server.captured_requests();
    assert!(requests.iter().any(|request| {
        request.contains("You are a deep research planner")
            && request.contains(&format!("Question: {question}"))
            && request.contains("Depth: quick (")
    }));
    let started = Instant::now();
    client
        .notify("session/cancel", json!({ "sessionId": session_id }))
        .await;
    let response = client
        .wait_response(prompt, Duration::from_secs(5), |_, _| json!({}))
        .await;
    assert_eq!(response["result"]["stopReason"], "cancelled");
    assert!(started.elapsed() < Duration::from_secs(2));
    let databases: Vec<_> = fs::read_dir(fixture.deep_research_dir())
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "db"))
        .map(|entry| entry.path())
        .collect();
    assert_eq!(databases.len(), 1);
    let states = query_strings(&databases[0], "SELECT state FROM deep_research_run").await;
    assert_eq!(states, vec!["interrupted".to_owned()]);
}

#[tokio::test]
async fn stress_acp_cancel_reprompt_and_transport_close_stays_clean() {
    let fixture = TestFixture::new("acp-cancel-transport-stress");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Hold,
            MockTurnReply::Text {
                text: "reprompt completed".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Hold,
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    assert!(client.initialize_v1().await.get("result").is_some());
    let session_id = client.new_session(&fixture.root).await;

    let first_prompt = client
        .begin_call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "hold the first cancellation prompt" }]
            }),
        )
        .await;
    server
        .wait_for_requests_async(1, Duration::from_secs(5))
        .await;
    client
        .notify("session/cancel", json!({ "sessionId": session_id }))
        .await;
    let cancelled = client
        .wait_response(first_prompt, Duration::from_secs(5), |_, _| json!({}))
        .await;
    assert_eq!(cancelled["result"]["stopReason"], "cancelled");

    let reprompt = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "complete the immediate reprompt" }]
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(reprompt["result"]["stopReason"], "end_turn");

    client
        .begin_call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "hold the transport-loss prompt" }]
            }),
        )
        .await;
    server
        .wait_for_requests_async(3, Duration::from_secs(5))
        .await;
    client.close_stdin();
    let exited = tokio::time::timeout(Duration::from_secs(4), client.child.wait()).await;
    match exited {
        Ok(Ok(status)) => assert!(status.success() || status.code().is_some()),
        Ok(Err(error)) => panic!("failed waiting for lh acp after transport close: {error}"),
        Err(_) => {
            let _ = client.child.kill().await;
            panic!("lh acp did not exit promptly after transport close");
        }
    }
}

#[tokio::test]
async fn stress_acp_prompt_churn_keeps_file_descriptors_bounded() {
    let fixture = TestFixture::new("acp-fd-churn");
    fixture.suppress_official_extensions();
    let mut high_frequency_sse = String::new();
    for index in 0..512 {
        let frame = json!({
            "choices": [{
                "delta": { "content": format!("chunk-{index} ") },
                "finish_reason": Value::Null
            }]
        });
        high_frequency_sse.push_str(&format!("data: {frame}\n\n"));
    }
    high_frequency_sse.push_str(
        "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":40}}\n\ndata: [DONE]\n\n",
    );
    let mut turns = vec![MockTurnReply::Raw {
        content_type: "text/event-stream",
        payload: high_frequency_sse,
    }];
    turns.extend((0..22).map(|_| MockTurnReply::Text {
        text: "churn reply".to_owned(),
        delay_ms: 0,
    }));
    let server = MockLlmServer::start(turns, "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    assert!(client.initialize_v1().await.get("result").is_some());
    let session_id = client.new_session(&fixture.root).await;
    for index in 0..2 {
        let response = client
            .call(
                "session/prompt",
                json!({
                    "sessionId": session_id,
                    "prompt": [{ "type": "text", "text": format!("warmup {index}") }]
                }),
                |_, _| json!({}),
            )
            .await;
        assert!(response.get("result").is_some());
    }
    let pid = client.child.id().unwrap();
    let warmup = sample_process_resources(pid);
    for index in 0..20 {
        let response = client
            .call(
                "session/prompt",
                json!({
                    "sessionId": session_id,
                    "prompt": [{ "type": "text", "text": format!("fd churn {index}") }]
                }),
                |_, _| json!({}),
            )
            .await;
        assert!(response.get("result").is_some());
    }
    let after = sample_process_resources(pid);
    if let (Some(before), Some(after_count)) = (warmup.fd_count, after.fd_count) {
        assert!(
            after_count <= before + 3,
            "FD grew from {before} to {after_count}"
        );
    }
    if let (Some(before), Some(after_rss)) = (warmup.rss_bytes, after.rss_bytes) {
        assert!(
            after_rss <= before.saturating_add(32 * 1024 * 1024),
            "RSS grew from {before} to {after_rss}"
        );
    }
    client.close_stdin();
    let exited = tokio::time::timeout(Duration::from_secs(3), client.child.wait()).await;
    if exited.is_err() {
        let _ = client.child.kill().await;
    }
}
