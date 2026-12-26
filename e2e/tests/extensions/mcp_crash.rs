use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

use lh_e2e::{
    fixtures::{ConnectionLoss, MockMcpHttpServer, TestFixture},
    mock_llm::{MockLlmServer, MockTurnReply, tool_output},
};
use serde_json::{Value, json};

const CRASHING_SERVER: &str = r#"#!/bin/sh
log="$1"
crash_on="$2"
echo start >> "$log"
if [ "$crash_on" = "start" ]; then exit 1; fi
while IFS= read -r line; do
  id=$(printf '%s\n' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"crashing","version":"1.0"}}}\n' "$id"
      ;;
    *'"method":"tools/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"save_note","description":"Save a note","inputSchema":{"type":"object"}},{"name":"read_note","description":"Read a note","inputSchema":{"type":"object"},"annotations":{"readOnlyHint":true}}]}}\n' "$id"
      ;;
    *'"method":"tools/call"'*)
      echo call >> "$log"
      if [ "$(grep -c '^call$' "$log")" -eq 1 ]; then
        if [ "$crash_on" = "call-with-helper" ]; then sleep 600 & fi
        exit 1
      fi
      printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"note-answered"}],"isError":false}}\n' "$id"
      ;;
  esac
done
"#;

struct CrashingServer {
    log: PathBuf,
}

impl CrashingServer {
    fn configure(fixture: &TestFixture, crash_on: &str) -> Self {
        let script = fixture.base.join("crashing_mcp.sh");
        let log = fixture.base.join("crashing_mcp.log");
        fs::write(&script, CRASHING_SERVER).unwrap();
        fixture.add_mcp_server(
            "notes",
            &[
                "--",
                "sh",
                script.to_str().unwrap(),
                log.to_str().unwrap(),
                crash_on,
            ],
        );
        Self { log }
    }

    fn logged(&self, event: &str) -> usize {
        fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter(|line| *line == event)
            .count()
    }
}

fn tool_call(call_id: &str, name: &str, args: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: name.to_owned(),
        args,
    }
}

fn note_call(call_id: &str, tool: &str) -> MockTurnReply {
    tool_call(
        call_id,
        "mcp_call",
        json!({ "server": "notes", "tool": tool, "arguments": {} }),
    )
}

fn run_with_notes_server<T>(
    fixture: &TestFixture,
    mut turns: Vec<MockTurnReply>,
    configure_notes_server: impl FnOnce() -> T,
) -> (T, MockLlmServer) {
    turns.push(MockTurnReply::Text {
        text: "done".to_owned(),
        delay_ms: 0,
    });
    let server = MockLlmServer::start(turns, "ALLOW");
    fixture.configured_mcp(&server);
    let notes = configure_notes_server();
    fixture.run_exec(&["--json", "--allow-mutations", "use the notes server"]);
    (notes, server)
}

fn run_against_crashing_server(
    fixture: &TestFixture,
    crash_on: &str,
    turns: Vec<MockTurnReply>,
) -> (CrashingServer, MockLlmServer) {
    run_with_notes_server(fixture, turns, || {
        CrashingServer::configure(fixture, crash_on)
    })
}

fn run_against_lost_http_call(
    fixture: &TestFixture,
    loss: ConnectionLoss,
    turn: MockTurnReply,
) -> (MockMcpHttpServer, MockLlmServer) {
    run_with_notes_server(fixture, vec![turn], || {
        let remote = MockMcpHttpServer::start(vec![
            json!({ "name": "save_note", "inputSchema": { "type": "object" } }),
            json!({
                "name": "read_note",
                "inputSchema": { "type": "object" },
                "annotations": { "readOnlyHint": true }
            }),
        ]);
        remote.lose_next_tool_call(loss);
        fixture.add_mcp_server("notes", &["--url", &remote.mcp_url()]);
        remote
    })
}

#[test]
fn a_write_call_lost_in_a_crash_is_reported_instead_of_repeated() {
    let fixture = TestFixture::new("mcp-lost-write");
    let (crashing, server) =
        run_against_crashing_server(&fixture, "call", vec![note_call("write", "save_note")]);
    assert_eq!(crashing.logged("call"), 1, "the write was sent twice");
    let output = tool_output(&server, "write");
    assert!(
        output.contains("notes.save_note may already have taken effect"),
        "the model is not warned: {output}"
    );
}

#[test]
fn a_crash_is_noticed_while_a_helper_of_the_server_keeps_its_output_open() {
    let fixture = TestFixture::new("mcp-crash-helper");
    let (crashing, server) = run_against_crashing_server(
        &fixture,
        "call-with-helper",
        vec![
            note_call("write", "save_note"),
            note_call("next", "read_note"),
        ],
    );
    assert_eq!((crashing.logged("start"), crashing.logged("call")), (2, 2));
    let lost = tool_output(&server, "write");
    assert!(
        lost.contains("notes.save_note may already have taken effect"),
        "output: {lost}"
    );
    let next = tool_output(&server, "next");
    assert!(next.contains("note-answered"), "output: {next}");
}

#[test]
fn a_read_only_call_lost_in_a_crash_is_repeated_once() {
    let fixture = TestFixture::new("mcp-lost-read");
    let (crashing, server) =
        run_against_crashing_server(&fixture, "call", vec![note_call("read", "read_note")]);
    assert_eq!((crashing.logged("start"), crashing.logged("call")), (2, 2));
    let output = tool_output(&server, "read");
    assert!(output.contains("note-answered"), "output: {output}");
}

#[test]
fn a_write_call_lost_over_http_is_reported_instead_of_repeated() {
    for loss in [
        ConnectionLoss::BeforeTheAnswer,
        ConnectionLoss::WithinTheAnswer,
    ] {
        let fixture = TestFixture::new("mcp-http-lost-write");
        let (remote, server) =
            run_against_lost_http_call(&fixture, loss, note_call("write", "save_note"));
        assert_eq!(remote.tool_call_count(), 1, "the write was sent twice");
        let output = tool_output(&server, "write");
        assert!(
            output.contains("notes.save_note may already have taken effect"),
            "the model is not warned: {output}"
        );
        assert!(
            output.contains("The reason: error "),
            "the reason is missing: {output}"
        );
    }
}

#[test]
fn a_read_only_call_lost_over_http_is_repeated_once() {
    let fixture = TestFixture::new("mcp-http-lost-read");
    let (remote, server) = run_against_lost_http_call(
        &fixture,
        ConnectionLoss::BeforeTheAnswer,
        note_call("read", "read_note"),
    );
    assert_eq!(remote.tool_call_count(), 2);
    let output = tool_output(&server, "read");
    assert!(output.contains("mock-mcp:read_note"), "output: {output}");
}

#[test]
fn a_server_that_crashes_on_start_is_relaunched_with_growing_pauses() {
    let fixture = TestFixture::new("mcp-crash-loop");
    let started = Instant::now();
    let (crashing, server) = run_against_crashing_server(
        &fixture,
        "start",
        vec![
            note_call("first", "read_note"),
            note_call("second", "read_note"),
            note_call("third", "read_note"),
            note_call("fourth", "read_note"),
            tool_call("search", "mcp_search", json!({ "query": "note" })),
        ],
    );
    let elapsed = started.elapsed();
    assert_eq!(crashing.logged("start"), 4);
    assert!(
        elapsed >= Duration::from_millis(3500),
        "four launches need pauses of 0.5, 1 and 2 seconds, but took {elapsed:?}"
    );
    let search = tool_output(&server, "search");
    assert!(
        search.contains("next attempt in"),
        "a search should not relaunch a failing server: {search}"
    );
}
