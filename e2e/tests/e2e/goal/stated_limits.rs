use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use lh_e2e::pty::{status_line, wait_for, wait_for_screen};
use serde_json::{Value, json};

use super::{fixture_with, last_message, open, read_notes, stored_status, text};

fn change_goal(call_id: &str, limits: &Value) -> MockTurnReply {
    let mut arguments = json!({ "status": "active", "progress_note": "going on" });
    for (key, value) in limits.as_object().unwrap() {
        arguments[key] = value.clone();
    }
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "update_goal".to_owned(),
        args: arguments,
    }
}

fn set_goal(call_id: &str, limits: &Value) -> MockTurnReply {
    let mut arguments = limits.clone();
    arguments["objective"] = json!("read the notes");
    arguments["criteria"] = json!("everything is read");
    change_goal(call_id, &arguments)
}

fn stored(fixture: &TestFixture, column: &str) -> Vec<String> {
    let session = fixture.session_ids().into_iter().next().unwrap();
    let database = fixture.session_db(&session);
    let sql = format!("SELECT CAST({column} AS TEXT) FROM session_goal");
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(query_strings(&database, &sql))
}

fn shown_by_exec(fixture: &TestFixture, prompt: &str) -> String {
    let output = fixture.run_exec(&["--allow-mutations", prompt]);
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn a_stated_turn_limit_pauses_and_counts_afresh_after_a_resume() {
    let server = MockLlmServer::start_texts(vec![
        set_goal("set", &json!({ "max_turns": 2 })),
        read_notes("read-1"),
        text("STEP_1"),
        read_notes("read-2"),
        text("STEP_2"),
    ]);
    let fixture = fixture_with("goal-stated-turns", &server);
    let mut pty = open(&fixture);
    pty.write("read the notes, stop after 2 turns\r").unwrap();
    let paused = wait_for(&mut pty, "Goal paused after 2 turns");
    assert!(
        paused.contains("Goal started · at most 2 turns"),
        "{paused}"
    );
    drop(pty);
    let answer = tool_output(&server, "set");
    assert!(answer.contains("up to 2 turns"), "{answer}");
    assert_eq!(server.request_count(), 5);

    let server = MockLlmServer::start_texts(vec![
        read_notes("read-3"),
        text("STEP_3"),
        read_notes("read-4"),
        text("STEP_4"),
    ]);
    fixture.install_mock_provider(&server.base_url());
    let mut pty = fixture.spawn_tui_with_args(&["resume", "--last"], &[], 120, 36);
    wait_for(&mut pty, "STEP_2");
    pty.write("/goal resume\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("STEP_4")
                && screen.contains("Goal paused after 2 turns")
                && !status_line(screen).contains("goal 2/2")
        },
        "the goal pauses at the same limit again",
    );
    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 4);
    assert!(last_message(&requests[2]).contains("[goal turn 2/2]"));
    assert_eq!(stored(&fixture, "stated_max_turns"), ["2"]);
}

#[test]
fn a_stated_limit_never_goes_beyond_the_configured_turns() {
    let server = MockLlmServer::start_texts(vec![
        set_goal("set", &json!({ "max_turns": 50 })),
        read_notes("read-1"),
        text("STEP_1"),
        read_notes("read-2"),
        text("STEP_2"),
    ]);
    let fixture = fixture_with("goal-stated-beyond", &server);
    fixture.configure_key("goal.max_turns", "2");
    let shown = shown_by_exec(&fixture, "read the notes, at most 50 turns");
    assert!(shown.contains("Goal started · at most 2 turns"), "{shown}");
    assert!(shown.contains("Goal paused after 2 turns"), "{shown}");
    let answer = tool_output(&server, "set");
    assert!(answer.contains("allow at most 2 turns"), "{answer}");
    assert_eq!(server.request_count(), 5);
}

#[test]
fn a_stated_token_limit_pauses_after_the_turn_that_reached_it() {
    let server = MockLlmServer::start_texts(vec![
        set_goal("zero", &json!({ "max_tokens": 0 })),
        set_goal("set", &json!({})),
        read_notes("read-1"),
        text("STEP_1"),
        change_goal("limit", &json!({ "max_tokens": 1 })),
        read_notes("read-2"),
        text("STEP_2"),
    ]);
    let fixture = fixture_with("goal-stated-tokens", &server);
    let mut pty = open(&fixture);
    pty.write("keep reading the notes\r").unwrap();
    let paused = wait_for(&mut pty, "of 1 tokens · /goal resume");
    assert!(
        paused.contains("Goal limited · at most 1 tokens"),
        "{paused}"
    );
    let refused = tool_output(&server, "zero");
    assert!(
        refused.contains("max_tokens must be a positive whole number"),
        "{refused}"
    );
    assert_eq!(server.request_count(), 7);
    assert_eq!(stored_status(&fixture), ["paused"]);
    let used: i64 = stored(&fixture, "used_tokens")[0].parse().unwrap();
    assert!(used > 1, "{used}");
    pty.write("/goal\r").unwrap();
    wait_for(&mut pty, "/1 tokens · ");
}
