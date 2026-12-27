use std::time::Duration;

use lh_e2e::mock_llm::MockLlmServer;
use lh_e2e::pty::{line_containing, wait_for};
use serde_json::json;

use super::{fixture_with, open, reopen, text, tool_call, wait_for_end_of_turn};

fn conversation_rows(screen: &str) -> Vec<String> {
    screen
        .lines()
        .skip(2)
        .take_while(|line| !line.contains("ROWS_DONE"))
        .map(|line| line.trim_end().to_owned())
        .collect()
}

#[test]
fn each_tool_row_tells_what_the_tool_did_and_looks_the_same_after_a_resume() {
    let server = MockLlmServer::start_texts(vec![
        tool_call(
            "write",
            "write",
            json!({ "path": "notes.txt", "content": "one\ntwo\nthree\n" }),
        ),
        tool_call(
            "read",
            "read",
            json!({ "path": "notes.txt", "offset": 2, "limit": 1 }),
        ),
        tool_call(
            "fails",
            "bash",
            json!({ "command": "echo early; echo b; echo c; echo LAST_WORDS; exit 3" }),
        ),
        tool_call("missing", "read", json!({ "path": "missing.txt" })),
        tool_call("slow", "bash", json!({ "command": "sleep 1.2" })),
        tool_call(
            "delegate",
            "subagent",
            json!({
                "action": "spawn",
                "agent": "explore",
                "task": "read every note of this project",
                "description": "read the notes"
            }),
        ),
        text("CHILD_REPORT"),
        tool_call(
            "ask",
            "ask",
            json!({ "questions": [{
                "question": "Which color?",
                "options": [{ "label": "blue" }, { "label": "red" }]
            }] }),
        ),
        text("ROWS_DONE"),
    ]);
    let fixture = fixture_with("tool-rows", &server);
    let mut pty = open(&fixture, 120, 40);
    pty.write("work\r").unwrap();
    pty.wait_for_screen(
        |screen| screen.contains("enter confirm"),
        "the question after the other tools",
        Duration::from_secs(20),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    pty.write("\r").unwrap();
    let live = wait_for_end_of_turn(&mut pty, "ROWS_DONE");

    let row = |needle: &str| line_containing(&live, needle).unwrap_or_else(|| panic!("{live}"));
    assert!(row("write notes.txt").contains("+3 -0"), "{live}");
    assert!(row("read notes.txt").contains("notes.txt:2-2 "), "{live}");
    let failed = row("bash echo early");
    assert!(failed.contains('✗') && failed.contains("exit 3"), "{live}");
    assert!(live.contains("╎ LAST_WORDS"), "{live}");
    assert!(!live.contains("╎ early"), "{live}");
    assert!(row("read missing.txt").contains('✗'), "{live}");
    let slow = row("bash sleep 1.2");
    assert!(slow.trim_end().ends_with('s'), "{live}");
    assert!(
        row("subagent").contains("subagent explore: read the notes"),
        "{live}"
    );
    assert!(row("ask").contains("ask Which color?"), "{live}");
    assert!(live.contains("╎ blue"), "{live}");

    drop(pty);
    let mut pty = reopen(&fixture, 120, 40);
    let resumed = wait_for(&mut pty, "ROWS_DONE");
    assert_eq!(conversation_rows(&resumed), conversation_rows(&live));
}
