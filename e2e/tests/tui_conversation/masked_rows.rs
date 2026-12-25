use std::fs;

use lh_e2e::mock_llm::MockLlmServer;
use lh_e2e::pty::{line_containing, submit_prompt, wait_for, wait_for_screen};
use serde_json::{Value, json};

use super::{fixture_with, open, reopen, text, tool_call};

const MARK: &str = "hidden from the model";

fn is_marked(screen: &str) -> bool {
    line_containing(screen, "read notes.txt").is_some_and(|row| row.contains(MARK))
}

fn is_masked(request: &Value) -> bool {
    request["messages"]
        .to_string()
        .contains("Tool output masked")
}

#[test]
fn a_tool_row_is_marked_exactly_while_the_model_does_not_get_its_output() {
    let server = MockLlmServer::start_texts(vec![
        tool_call("read", "read", json!({ "path": "notes.txt" })),
        text("FIRST_REPLY"),
        text("SECOND_REPLY"),
        text("THIRD_REPLY"),
        text("SHORT_SUMMARY"),
        text("FOURTH_REPLY"),
    ]);
    let fixture = fixture_with("masked-rows", &server);
    fs::write(fixture.root.join("notes.txt"), "a note\n".repeat(600)).unwrap();
    let mut pty = open(&fixture, 120, 40);
    submit_prompt(&mut pty, "FIRST_PROMPT", "FIRST_REPLY");
    let answered = wait_for(&mut pty, "ctx ");
    assert!(!is_marked(&answered), "{answered}");
    submit_prompt(&mut pty, "SECOND_PROMPT", "SECOND_REPLY");
    wait_for_screen(&mut pty, is_marked, "the mark after the second turn");
    submit_prompt(&mut pty, "THIRD_PROMPT", "THIRD_REPLY");

    drop(pty);
    let mut pty = reopen(&fixture, 120, 40);
    let resumed = wait_for(&mut pty, "THIRD_REPLY");
    assert!(is_marked(&resumed), "{resumed}");

    pty.write("/compact\r\r").unwrap();
    let compacted = wait_for_screen(
        &mut pty,
        |screen| screen.contains("older messages summarized") && !is_marked(screen),
        "no mark on an output that is summarized",
    );
    assert!(compacted.contains("read notes.txt"), "{compacted}");
    submit_prompt(&mut pty, "FOURTH_PROMPT", "FOURTH_REPLY");

    let requests = server.captured_json_requests();
    let masked: Vec<bool> = requests.iter().map(is_masked).collect();
    assert_eq!(masked, [false, false, false, true, false, false]);
}
