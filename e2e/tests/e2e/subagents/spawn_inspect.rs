use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::{Value, json};

#[test]
fn subagent_spawn_inspect_and_cancel_report_durable_state() {
    let fixture = TestFixture::new("subagent-spawn-inspect");
    fixture.suppress_official_extensions();
    let label = "read the layout of the repository ".repeat(5);
    let label = label.trim();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "sub-inspect-empty".to_owned(),
                name: "subagent".to_owned(),
                args: json!({ "action": "inspect" }),
            },
            MockTurnReply::ToolCall {
                call_id: "sub-spawn-1".to_owned(),
                name: "subagent".to_owned(),
                args: json!({
                    "action": "spawn",
                    "agent": "explore",
                    "task": "check repo layout",
                    "description": label
                }),
            },
            MockTurnReply::Text {
                text: "CHILD_LAYOUT_OK".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::ToolCall {
                call_id: "sub-inspect-list".to_owned(),
                name: "subagent".to_owned(),
                args: json!({ "action": "inspect" }),
            },
            MockTurnReply::Text {
                text: "spawn and inspect complete".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let run = fixture.run_exec(&["--json", "--allow-mutations", "exercise subagent inspect"]);
    let session_id = serde_json::from_slice::<Value>(&run.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();

    assert!(
        tool_output(&server, "sub-inspect-empty")
            .contains("No subagents recorded in this session.")
    );
    assert!(tool_output(&server, "sub-spawn-1").contains("CHILD_LAYOUT_OK"));
    let list_out = tool_output(&server, "sub-inspect-list");
    assert!(
        list_out.contains("explore") && list_out.contains("completed") && list_out.contains(label),
        "inspect list: {list_out}"
    );

    let rt = tokio::runtime::Runtime::new().unwrap();
    let child_ids = rt.block_on(query_strings(
        &fixture.sessions_dir().join(format!("{session_id}.db")),
        "SELECT child_id FROM child_run WHERE state = 'completed' AND resumable = 1",
    ));
    assert_eq!(
        child_ids.len(),
        1,
        "expected 1 resumable completed child: {child_ids:?}"
    );
}

#[test]
fn a_model_that_is_in_no_list_works_for_subagents_too() {
    let fixture = TestFixture::new("subagent-unlisted-model");
    fixture.suppress_official_extensions();
    let spawn = |call_id: &str, model: Option<&str>| MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "subagent".to_owned(),
        args: json!({
            "action": "spawn", "agent": "explore", "task": "look", "description": "look",
            "model": model,
        }),
    };
    let text = |text: &str| MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    };
    let server = MockLlmServer::start(
        vec![
            spawn("same-model", None),
            text("CHILD_ANSWER"),
            spawn("unknown-provider", Some("nowhere/m1")),
            text("done"),
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/unlisted");
    fixture.run_exec(&["--json", "--allow-mutations", "delegate"]);
    let answered = tool_output(&server, "same-model");
    assert!(answered.contains("CHILD_ANSWER"), "{answered}");
    let refused = tool_output(&server, "unknown-provider");
    assert!(
        refused.contains("model nowhere/m1: unknown provider nowhere"),
        "{refused}"
    );
}

#[test]
fn child_run_and_debug_log_record_real_elapsed_and_retry_timestamps() {
    let fixture = TestFixture::new("subagent-timestamps");
    fixture.suppress_official_extensions();
    let server = timed_subagent_server(
        "spawn-timed",
        json!({
            "action": "spawn",
            "agent": "explore",
            "task": "first timed run",
            "description": "timed explore"
        }),
        "FIRST_TIMED_DONE",
        "parent done first",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let first = fixture.run_exec(&["--json", "--allow-mutations", "spawn timed child"]);
    let session_id = serde_json::from_slice::<Value>(&first.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let session_db = fixture.sessions_dir().join(format!("{session_id}.db"));
    let debug_log = fixture.session_dir(&session_id).join("debug.jsonl");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (child_id, started_at_ms, ended_at_ms) = completed_child_run_bounds(&rt, &session_db);
    assert!(
        ended_at_ms - started_at_ms >= 20,
        "expected elapsed >= 20ms in child_run, got started={started_at_ms} ended={ended_at_ms}"
    );
    let first_events = child_lifecycle_events(&debug_log, &child_id);
    let first_running = phase_timestamp(&first_events, "running");
    let first_completed = phase_timestamp(&first_events, "completed");
    assert!(
        first_completed - first_running >= 20,
        "expected elapsed >= 20ms in debug.jsonl, got {first_events:?}"
    );

    std::thread::sleep(std::time::Duration::from_millis(30));

    let resume_server = timed_subagent_server(
        "resume-timed",
        json!({
            "action": "resume",
            "child_id": child_id,
            "task": "second timed run"
        }),
        "SECOND_TIMED_DONE",
        "parent done second",
    );
    fixture.install_mock_provider(&resume_server.base_url());
    fixture.run_exec(&[
        "--json",
        "--allow-mutations",
        "--session",
        &session_id,
        "resume timed child",
    ]);

    assert_retry_timestamps(&rt, &session_db, &debug_log, &child_id, first_completed);
}

fn timed_subagent_server(
    call_id: &str,
    subagent_args: Value,
    child_text: &str,
    parent_text: &str,
) -> MockLlmServer {
    MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: call_id.to_owned(),
                name: "subagent".to_owned(),
                args: subagent_args,
            },
            MockTurnReply::Text {
                text: child_text.to_owned(),
                delay_ms: 60,
            },
            MockTurnReply::Text {
                text: parent_text.to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    )
}

fn completed_child_run_bounds(
    rt: &tokio::runtime::Runtime,
    session_db: &std::path::Path,
) -> (String, i64, i64) {
    let rows = rt.block_on(query_strings(
        session_db,
        "SELECT child_id || '|' || started_at_ms || '|' || ended_at_ms FROM child_run WHERE state = 'completed'",
    ));
    assert_eq!(
        rows.len(),
        1,
        "expected 1 completed child_run row: {rows:?}"
    );
    let mut parts = rows[0].split('|');
    let child_id = parts.next().unwrap().to_owned();
    let started_at_ms: i64 = parts.next().unwrap().parse().unwrap();
    let ended_at_ms: i64 = parts.next().unwrap().parse().unwrap();
    (child_id, started_at_ms, ended_at_ms)
}

fn assert_retry_timestamps(
    rt: &tokio::runtime::Runtime,
    session_db: &std::path::Path,
    debug_log: &std::path::Path,
    child_id: &str,
    first_completed: i64,
) {
    let retry_rows = rt.block_on(query_strings(
        session_db,
        &format!("SELECT started_at_ms || '|' || ended_at_ms FROM child_run WHERE child_id = '{child_id}'"),
    ));
    let mut retry_parts = retry_rows[0].split('|');
    let retry_started_at_ms: i64 = retry_parts.next().unwrap().parse().unwrap();
    let retry_ended_at_ms: i64 = retry_parts.next().unwrap().parse().unwrap();
    assert!(
        retry_started_at_ms >= first_completed,
        "expected retry started_at_ms ({retry_started_at_ms}) >= first completed ({first_completed})"
    );
    assert!(
        retry_ended_at_ms - retry_started_at_ms >= 20,
        "expected retry elapsed >= 20ms, got started={retry_started_at_ms} ended={retry_ended_at_ms}"
    );
    let all_events = child_lifecycle_events(debug_log, child_id);
    let queued_times = phase_timestamps(&all_events, "queued");
    let running_times = phase_timestamps(&all_events, "running");
    let completed_times = phase_timestamps(&all_events, "completed");
    assert!(
        queued_times.len() >= 2 && running_times.len() >= 2 && completed_times.len() >= 2,
        "expected at least 2 full lifecycle sequences in debug.jsonl: {all_events:?}"
    );
    let retry_queued = *queued_times.last().unwrap();
    let retry_running = *running_times.last().unwrap();
    let retry_completed = *completed_times.last().unwrap();
    assert!(
        retry_queued >= first_completed,
        "expected retry queued ({retry_queued}) >= first completed ({first_completed}): {all_events:?}"
    );
    assert!(
        retry_running >= retry_queued && retry_completed - retry_running >= 20,
        "expected monotonic retry timestamps with >= 20ms elapsed: {all_events:?}"
    );
}

fn child_lifecycle_events(log_path: &std::path::Path, child_id: &str) -> Vec<(String, i64)> {
    let raw = std::fs::read_to_string(log_path).unwrap_or_default();
    raw.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|event| event["kind"] == "child_lifecycle" && event["child_id"] == child_id)
        .filter_map(|event| {
            let phase = event["phase"].as_str()?.to_owned();
            let ts = event["timestamp_ms"].as_i64()?;
            Some((phase, ts))
        })
        .collect()
}

fn phase_timestamp(events: &[(String, i64)], phase: &str) -> i64 {
    events
        .iter()
        .find(|(event_phase, _)| event_phase == phase)
        .unwrap_or_else(|| panic!("missing phase {phase} in {events:?}"))
        .1
}

fn phase_timestamps(events: &[(String, i64)], phase: &str) -> Vec<i64> {
    events
        .iter()
        .filter(|(event_phase, _)| event_phase == phase)
        .map(|(_, ts)| *ts)
        .collect()
}
