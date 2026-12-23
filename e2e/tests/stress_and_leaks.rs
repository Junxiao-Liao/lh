#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    fs,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use lh_e2e::acp_client::AcpClient;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::resources::{ChildGuard, sample_process_resources};
#[cfg(unix)]
use lh_e2e::resources::descendant_pids;
use serde_json::{Value, json};

fn binary() -> &'static str {
    lh_e2e::lh_bin()
}

fn exec_command(fixture: &TestFixture, lease_policy: &str, prompt: &str) -> Command {
    let mut command = Command::new(binary());
    command
        .args(["exec", "--json", "--allow-mutations", prompt])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .env("LH_DB_LEASE_POLICY", lease_policy)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn run_exec_command(mut command: Command) -> Output {
    command
        .output()
        .unwrap_or_else(|error| panic!("failed to run lh exec: {error}"))
}

fn configure_mock(fixture: &TestFixture, server: &MockLlmServer) {
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
}

fn assert_successful_json(output: &Output) -> Value {
    assert_eq!(
        output.status.code(),
        Some(0),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn stress_exclusive_lease_policy_survives_concurrent_exec_contention() {
    let fixture = TestFixture::new("exclusive-lease-contention");
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "concurrency complete".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    configure_mock(&fixture, &server);
    let outputs = thread::scope(|scope| {
        let mut handles = Vec::new();
        for index in 0..8 {
            let fixture = &fixture;
            handles.push(scope.spawn(move || {
                run_exec_command(exec_command(
                    fixture,
                    "exclusive",
                    &format!("concurrent lease write {index}"),
                ))
            }));
        }
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(outputs.len(), 8);
    for output in &outputs {
        let json = assert_successful_json(output);
        assert_eq!(json["status"], "completed", "exec json: {json}");
    }
    assert!(
        fixture.project_config_value("model").as_deref() == Some("mock/m1"),
        "model configuration survives exclusive-lease contention"
    );
}

#[test]
fn stress_wal_policy_recovers_after_sigkill_during_active_turn() {
    let fixture = TestFixture::new("wal-kill-recovery");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Hold,
            MockTurnReply::Text {
                text: "fresh process recovered".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    configure_mock(&fixture, &server);
    let mut killed =
        ChildGuard::spawn(exec_command(&fixture, "wal", "hold this turn before kill")).unwrap();
    server.wait_for_request(Duration::from_secs(8));
    killed.kill().unwrap();
    let _ = killed.wait().unwrap();
    drop(killed);

    let recovered_outputs = thread::scope(|scope| {
        let mut handles = Vec::new();
        for index in 0..8 {
            let fixture = &fixture;
            handles.push(scope.spawn(move || {
                run_exec_command(exec_command(
                    fixture,
                    "wal",
                    &format!("open and write after the killed process {index}"),
                ))
            }));
        }
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(recovered_outputs.len(), 8);
    for recovered in &recovered_outputs {
        let json = assert_successful_json(recovered);
        assert_eq!(json["status"], "completed", "recovery json: {json}");
    }
}

#[cfg(unix)]
fn unix_pid_exists(pid: u32) -> bool {
    match nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid as i32), None) {
        Ok(()) => true,
        Err(nix::errno::Errno::EPERM) => true,
        Err(_) => false,
    }
}

#[cfg(unix)]
fn assert_nested_cancel_reaps_process_tree(
    tag: &str,
    signal: nix::sys::signal::Signal,
    signal_count: usize,
) {
    let fixture = TestFixture::new(tag);
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "nested_bash".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": "sh -c 'sleep 30 & wait'" }),
            },
            MockTurnReply::Text {
                text: "unreachable after cancellation".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    configure_mock(&fixture, &server);
    let mut command = Command::new(binary());
    command
        .args(["exec", "--json", "--allow-mutations", "run nested sleep"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = ChildGuard::spawn(command).unwrap();
    let root_pid = child.id();
    let deadline = Instant::now() + Duration::from_secs(8);
    let descendants = loop {
        let descendants = descendant_pids(root_pid);
        if !descendants.is_empty() {
            break descendants;
        }
        assert!(
            Instant::now() < deadline,
            "nested bash descendants never appeared"
        );
        thread::sleep(Duration::from_millis(30));
    };
    for _ in 0..signal_count {
        nix::sys::signal::kill(nix::unistd::Pid::from_raw(root_pid as i32), signal).unwrap();
    }
    let wait_started = Instant::now();
    let status = child.wait().unwrap();
    assert!(
        wait_started.elapsed() < Duration::from_secs(5),
        "lh did not exit promptly after {signal}: {status:?}"
    );
    let cleanup_deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let survivors = descendants
            .iter()
            .copied()
            .filter(|pid| unix_pid_exists(*pid))
            .collect::<Vec<_>>();
        if survivors.is_empty() {
            break;
        }
        assert!(
            Instant::now() < cleanup_deadline,
            "descendant processes survived lh cancellation: {survivors:?}"
        );
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        descendant_pids(root_pid).is_empty(),
        "lh process tree still has descendants after cancellation"
    );
}

#[cfg(unix)]
#[test]
fn stress_interrupting_exec_reaps_nested_bash_process_tree() {
    use nix::sys::signal::Signal;
    assert_nested_cancel_reaps_process_tree("cancel-sigint", Signal::SIGINT, 1);
    assert_nested_cancel_reaps_process_tree("cancel-repeat-sigint", Signal::SIGINT, 2);
    assert_nested_cancel_reaps_process_tree("cancel-sigterm", Signal::SIGTERM, 1);
}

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
    let session_dir = fixture.root.join(".agents/sessions").join(session);
    let output_files = fs::read_dir(&session_dir)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", session_dir.display()))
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
        bodies
            .iter()
            .any(|body| body.contains("line-2199-abcdefghijklmnopqrstuvwxyz")
                || body.contains("output file")
                || body.contains("omitted")),
        "follow-up request records bounded large-output handling: {bodies:?}"
    );
}

#[tokio::test]
async fn stress_deep_research_scout_saturation_cancels_without_leaking_turn() {
    let fixture = TestFixture::new("deep-research-scout-cancel");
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
    fixture.configure_key_async("approval.mode", "yolo").await;
    let mut client = AcpClient::spawn(&fixture.root, &fixture.home).await;
    client
        .call(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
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
    assert!(
        requests.iter().any(|request| {
            request.contains("You are a deep research planner")
                && request.contains(&format!("Question: {question}"))
                && request.contains("Depth: quick (")
        }),
        "planner request must preserve literal template notation in the question while substituting the template's own depth"
    );
    let started = Instant::now();
    client
        .notify("session/cancel", json!({ "sessionId": session_id }))
        .await;
    let response = client
        .wait_response(prompt, Duration::from_secs(5), |_, _| json!({}))
        .await;
    assert_eq!(
        response["result"]["stopReason"], "cancelled",
        "saturated deep-research cancellation: {response}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "saturated scout cancellation took {:?}",
        started.elapsed()
    );
    let databases = fs::read_dir(fixture.root.join(".agents/deep_research"))
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "db"))
        .map(|entry| entry.path())
        .collect::<Vec<_>>();
    assert_eq!(databases.len(), 1, "deep research databases: {databases:?}");
    let database = turso::Builder::new_local(databases[0].to_str().unwrap())
        .build()
        .await
        .unwrap()
        .connect()
        .unwrap();
    let mut rows = database
        .query("SELECT state FROM deep_research_run", ())
        .await
        .unwrap();
    let mut states = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        states.push(row.get::<String>(0).unwrap());
    }
    assert_eq!(states, vec!["interrupted".to_owned()]);
}

#[tokio::test]
async fn stress_acp_cancel_reprompt_and_transport_close_stays_clean() {
    let fixture = TestFixture::new("acp-cancel-transport-stress");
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
    let mut client = AcpClient::spawn(&fixture.root, &fixture.home).await;
    let initialized = client
        .call(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        initialized.get("result").is_some(),
        "initialize: {initialized}"
    );
    let created = client
        .call(
            "session/new",
            json!({
                "cwd": fixture.root,
                "mcpServers": []
            }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();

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
    assert_eq!(
        cancelled["result"]["stopReason"], "cancelled",
        "first prompt cancel response: {cancelled}"
    );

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
    assert_eq!(
        reprompt["result"]["stopReason"], "end_turn",
        "immediate reprompt response: {reprompt}"
    );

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
        Ok(Ok(status)) => assert!(
            status.success() || status.code().is_some(),
            "lh acp exited after transport close with {status:?}"
        ),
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
    let mut client = AcpClient::spawn(&fixture.root, &fixture.home).await;
    let initialized = client
        .call(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        initialized.get("result").is_some(),
        "initialize: {initialized}"
    );
    let created = client
        .call(
            "session/new",
            json!({
                "cwd": fixture.root,
                "mcpServers": []
            }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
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
        assert!(
            response.get("result").is_some(),
            "warmup prompt: {response}"
        );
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
        assert!(
            response.get("result").is_some(),
            "churn prompt {index}: {response}"
        );
    }
    let after = sample_process_resources(pid);
    if let (Some(before), Some(after_count)) = (warmup.fd_count, after.fd_count) {
        assert!(
            after_count <= before + 3,
            "lh acp FD count grew from {before} to {after_count} across prompt churn"
        );
    }
    if let (Some(before), Some(after_rss)) = (warmup.rss_bytes, after.rss_bytes) {
        assert!(
            after_rss <= before.saturating_add(32 * 1024 * 1024),
            "lh acp RSS grew from {before} to {after_rss} across prompt churn"
        );
    }
    client.close_stdin();
    let exited = tokio::time::timeout(Duration::from_secs(3), client.child.wait()).await;
    if exited.is_err() {
        let _ = client.child.kill().await;
    }
}
