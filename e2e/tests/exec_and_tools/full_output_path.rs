use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, request_role_text, tool_output};
use serde_json::{Value, json};

use super::session_id;

const LAST_LINE: &str = "6000";

fn print_many_lines() -> &'static str {
    if cfg!(windows) {
        "1..6000"
    } else {
        "seq 1 6000"
    }
}

fn text_reply(text: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    }
}

fn tool_reply(call_id: &str, name: &str, args: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: name.to_owned(),
        args,
    }
}

fn start_mock(fixture: &TestFixture, turns: Vec<MockTurnReply>, review: &str) -> MockLlmServer {
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(turns, review);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    server
}

fn advertised_path(text: &str, label: &str) -> PathBuf {
    let (_, rest) = text
        .split_once(label)
        .unwrap_or_else(|| panic!("missing {label:?} in: {text}"));
    let line = rest.lines().next().unwrap();
    PathBuf::from(line.trim_end_matches([']', '.']).trim())
}

fn assert_readable_full_output(path: &Path) {
    assert!(
        path.is_absolute(),
        "the advertised path must be absolute: {}",
        path.display()
    );
    let text = fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    assert!(text.contains(LAST_LINE), "incomplete output: {text}");
}

fn jsonl_output_file(stdout: &[u8], call_id: &str) -> PathBuf {
    String::from_utf8_lossy(stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|event| event["call_id"] == call_id)
        .find_map(|event| event["output_file"].as_str().map(PathBuf::from))
        .unwrap_or_else(|| {
            panic!(
                "missing output_file for {call_id}: {}",
                String::from_utf8_lossy(stdout)
            )
        })
}

#[test]
fn truncated_output_names_a_file_the_model_can_read_without_approval() {
    let fixture = TestFixture::new("full-output-read");
    let first = start_mock(
        &fixture,
        vec![
            tool_reply(
                "long-output",
                "bash",
                json!({ "command": print_many_lines() }),
            ),
            text_reply("printed"),
        ],
        "ALLOW",
    );
    let printed = fixture.run_exec(&["--jsonl", "--allow-mutations", "print many lines"]);
    let path = advertised_path(&tool_output(&first, "long-output"), "Full output: ");
    assert_readable_full_output(&path);
    assert_eq!(jsonl_output_file(&printed.stdout, "long-output"), path);

    let project_file = fixture.project_paths().workspace_metadata_file();
    let second = start_mock(
        &fixture,
        vec![
            tool_reply(
                "read-full-output",
                "read",
                json!({ "path": path, "offset": 5990 }),
            ),
            tool_reply(
                "read-project-state",
                "read",
                json!({ "path": project_file }),
            ),
            text_reply("read"),
        ],
        "ASK the user decides",
    );
    fixture.run_exec(&["--json", "read the full output"]);
    let served = tool_output(&second, "read-full-output");
    assert!(
        served.contains("5990") && served.contains(LAST_LINE),
        "the full output was not served: {served}"
    );
    let refused = tool_output(&second, "read-project-state");
    assert!(
        refused.contains("rejected") && !refused.contains("canonical_root"),
        "other lh state must still need approval: {refused}"
    );
}

#[test]
fn masked_output_and_background_notifications_name_readable_files() {
    let fixture = TestFixture::new("full-output-masked");
    let server = start_mock(
        &fixture,
        vec![
            tool_reply(
                "long-output",
                "bash",
                json!({ "command": print_many_lines() }),
            ),
            tool_reply(
                "background-output",
                "bash",
                json!({ "command": print_many_lines(), "disposition": "background" }),
            ),
            tool_reply(
                "wait",
                "bash",
                json!({ "command": if cfg!(windows) { "Start-Sleep 3" } else { "sleep 3" } }),
            ),
            text_reply("printed"),
            text_reply("second"),
            text_reply("third"),
        ],
        "ALLOW",
    );
    let id = session_id(&fixture.run_exec(&["--json", "--allow-mutations", "print many lines"]));
    for prompt in ["second prompt", "third prompt"] {
        fixture.run_exec(&["--json", "--session", &id, prompt]);
    }

    let masked = tool_output(&server, "long-output");
    assert!(
        masked.contains("Tool output masked"),
        "not masked: {masked}"
    );
    assert_readable_full_output(&advertised_path(&masked, "full output at "));

    let last_request = server.recorded_json_requests().pop().unwrap();
    let user_text = request_role_text(&last_request, "user");
    let (_, notification) = user_text
        .split_once("Background task ")
        .unwrap_or_else(|| panic!("missing task notification: {user_text}"));
    assert_readable_full_output(&advertised_path(notification, "Full output: "));
}

#[test]
fn long_subagent_report_names_a_readable_file() {
    let fixture = TestFixture::new("full-report-path");
    let report = (1..=6000)
        .map(|line| line.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let server = start_mock(
        &fixture,
        vec![
            tool_reply(
                "long-report",
                "subagent",
                json!({
                    "action": "spawn",
                    "agent": "explore",
                    "task": "report every line",
                    "description": "long report"
                }),
            ),
            text_reply(&report),
            text_reply("reported"),
        ],
        "ALLOW",
    );
    let delegated = fixture.run_exec(&["--json", "--allow-mutations", "delegate a long report"]);
    let output = tool_output(&server, "long-report");
    assert_readable_full_output(&advertised_path(&output, "Full report: "));
    assert_readable_full_output(&advertised_path(&output, "Full output: "));

    let result: Value = serde_json::from_slice(&delegated.stdout).unwrap();
    let inspecting = start_mock(
        &fixture,
        vec![
            tool_reply(
                "inspect-report",
                "subagent",
                json!({ "action": "inspect", "child_id": result["children"][0]["child_id"] }),
            ),
            text_reply("inspected"),
        ],
        "ALLOW",
    );
    let id = session_id(&delegated);
    fixture.run_exec(&["--json", "--session", &id, "inspect the child"]);
    let inspection = tool_output(&inspecting, "inspect-report");
    let (_, body) = inspection.split_once("\n\n").unwrap();
    let details: Value = serde_json::Deserializer::from_str(body)
        .into_iter()
        .next()
        .unwrap()
        .unwrap();
    assert_readable_full_output(Path::new(details["output_spool_path"].as_str().unwrap()));
}

fn research_turns(passage_id: &str) -> Vec<MockTurnReply> {
    vec![
        tool_reply(
            "research",
            "deep_research",
            json!({
                "action": "run",
                "question": "which project is this",
                "depth": "quick",
                "search_tools": [],
                "fetch_tools": []
            }),
        ),
        text_reply(
            &json!({
                "outline": ["Project"],
                "gaps": [{ "id": "g1", "description": "find the project", "priority": 1 }]
            })
            .to_string(),
        ),
        text_reply(
            &json!({ "searches": [], "fetches": [], "reads": [{ "path": "AGENTS.md" }] })
                .to_string(),
        ),
        text_reply(&json!({ "answered_gap_ids": ["g1"], "reason": "found" }).to_string()),
        text_reply(
            &json!({
                "summary": "A test project",
                "sections": [{
                    "heading": "Project",
                    "claims": [{
                        "text": "It is a test project",
                        "citations": [{ "passage_id": passage_id, "quote": "test project" }]
                    }]
                }],
                "limitations": []
            })
            .to_string(),
        ),
        text_reply(
            &json!({
                "verdicts": [{ "claim_index": 0, "verdict": "supported", "rationale": "stated" }]
            })
            .to_string(),
        ),
        text_reply("researched"),
    ]
}

#[test]
fn deep_research_report_names_readable_passage_files() {
    let fixture = TestFixture::new("full-output-research");
    let first = start_mock(&fixture, research_turns("p-00000000"), "ALLOW");
    fixture.run_exec(&["--json", "--allow-mutations", "research the project"]);
    drop(first);
    let passage_id = fs::read_dir(fixture.deep_research_dir())
        .unwrap()
        .filter_map(|entry| fs::read_dir(entry.unwrap().path().join("passages")).ok())
        .flatten()
        .find_map(|entry| {
            entry
                .unwrap()
                .path()
                .file_stem()?
                .to_str()
                .map(str::to_owned)
        })
        .expect("a retained passage");

    let server = start_mock(&fixture, research_turns(&passage_id), "ALLOW");
    fixture.run_exec(&["--json", "--allow-mutations", "research the project"]);
    let report = tool_output(&server, "research");
    let (_, rest) = report
        .split_once("passage: `")
        .unwrap_or_else(|| panic!("missing passage file: {report}"));
    let path = PathBuf::from(rest.split_once('`').unwrap().0);
    assert!(path.is_absolute(), "not absolute: {}", path.display());
    assert!(fs::read_to_string(&path).unwrap().contains("test project"));
}

#[tokio::test]
async fn reloaded_acp_session_points_the_editor_at_the_full_output_file() {
    let fixture = TestFixture::new("full-output-acp");
    let first = start_mock(
        &fixture,
        vec![
            tool_reply(
                "long-output",
                "bash",
                json!({ "command": print_many_lines() }),
            ),
            text_reply("printed"),
        ],
        "ALLOW",
    );
    let id = session_id(&fixture.run_exec(&["--json", "--allow-mutations", "print many lines"]));
    drop(first);

    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let loaded = client
        .call(
            "session/load",
            json!({ "sessionId": id, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(loaded.get("error").is_none(), "load failed: {loaded}");
    let update = client
        .wait_for_update(
            |message| {
                message["params"]["update"]["sessionUpdate"] == "tool_call_update"
                    && message["params"]["update"]["toolCallId"] == "long-output"
            },
            |_, _| json!({}),
        )
        .await;
    let location = update
        .pointer("/params/update/locations/0/path")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("missing output location: {update}"));
    assert_readable_full_output(Path::new(location));
    let _ = client.child.kill().await;
}

#[cfg(unix)]
#[test]
fn a_process_left_in_the_background_neither_delays_nor_changes_the_finished_command() {
    let fixture = TestFixture::new("full-output-leftover");
    let server = start_mock(
        &fixture,
        vec![
            tool_reply(
                "leaves-a-writer",
                "bash",
                json!({ "command": "seq 1 6000; (while [ ! -e stop ]; do seq 700001 706000; sleep 0.02; done) &", "timeout": 10 }),
            ),
            tool_reply(
                "later-command",
                "bash",
                json!({ "command": "sleep 1; touch stop" }),
            ),
            text_reply("done"),
        ],
        "ALLOW",
    );
    let started = Instant::now();
    fixture.run_exec(&["--json", "--allow-mutations", "start a server"]);
    let took = started.elapsed();
    assert!(took < Duration::from_secs(8), "took {took:?}");

    let result = tool_output(&server, "leaves-a-writer");
    let saved = fs::read_to_string(advertised_path(&result, "Full output: ")).unwrap();
    assert!(
        saved.starts_with("1\n2\n3\n"),
        "the saved output was replaced: {}",
        saved.lines().take(3).collect::<Vec<_>>().join(" ")
    );
}
