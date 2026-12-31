use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{
    MockLlmServer, MockTurnReply, request_system_text, request_tool_names, tool_output,
};
use lh_e2e::pty::{status_line, wait_for, wait_for_screen};
use serde_json::{Value, json};

use super::{fixture_with, last_message, open, read_notes, stored_status, text, update_goal};

const REQUEST: &str = "keep going until the notes are read twice";

fn call_update_goal(call_id: &str, arguments: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "update_goal".to_owned(),
        args: arguments,
    }
}

fn set_goal(call_id: &str, objective: &str) -> MockTurnReply {
    call_update_goal(
        call_id,
        json!({ "status": "active", "objective": objective, "criteria": "two reads of notes.txt" }),
    )
}

fn run(fixture: &TestFixture, prompt: &str) -> String {
    let output = fixture.run_exec(&["--allow-mutations", prompt]);
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn the_model_sets_a_goal_that_was_asked_for_in_plain_words() {
    let server = MockLlmServer::start_texts(vec![
        set_goal("set", "read the notes twice"),
        read_notes("read-1"),
        text("FIRST_STEP"),
        MockTurnReply::GatedPartialText {
            prefix: "SECOND_STEP".to_owned(),
        },
        update_goal("completed", "both reads are done"),
        text("ALL_DONE"),
    ]);
    let fixture = fixture_with("goal-plain-words", &server);
    let mut pty = open(&fixture);
    pty.write(&format!("{REQUEST}\r")).unwrap();
    let screen = wait_for_screen(
        &mut pty,
        |screen| screen.contains("SECOND_STEP") && status_line(screen).contains("goal 2/64"),
        "the second turn of the goal",
    );
    assert!(
        screen.contains("update_goal read the notes twice") && screen.contains("Goal started"),
        "{screen}"
    );
    server.release_holds();
    let screen = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Goal completed") && !screen.contains("running"),
        "the end of the goal",
    );
    assert!(!status_line(&screen).contains("goal"), "{screen}");
    pty.write("/goal\r").unwrap();
    wait_for(&mut pty, "Reached when: two reads of notes.txt");
    let answer = tool_output(&server, "set");
    assert!(answer.contains("up to 64 turns"), "{answer}");
    let requests = server.recorded_json_requests();
    assert!(last_message(&requests[3]).contains("[goal turn 2/64]"));
    let description = requests[0]["tools"].to_string();
    assert!(
        description.contains("Set one only when the user asks")
            && description.contains("is no request"),
        "{description}"
    );
    for request in &requests {
        assert_eq!(
            request_system_text(request),
            request_system_text(&requests[0])
        );
        assert_eq!(request["tools"], requests[0]["tools"]);
    }
}

#[test]
fn a_goal_set_and_reached_in_one_turn_says_that_it_is_completed() {
    let server = MockLlmServer::start_texts(vec![
        set_goal("set", "read the notes"),
        update_goal("completed", "read"),
        text("ALL_DONE"),
    ]);
    let fixture = fixture_with("goal-plain-one-turn", &server);
    let shown = run(&fixture, REQUEST);
    assert!(shown.contains("Goal started"), "{shown}");
    assert!(shown.contains("Goal completed"), "{shown}");
    assert_eq!(server.request_count(), 3);
}

#[test]
fn the_model_cannot_replace_an_active_goal_or_set_one_without_criteria() {
    let server = MockLlmServer::start_texts(vec![
        call_update_goal(
            "no-criteria",
            json!({ "status": "active", "objective": "do it" }),
        ),
        call_update_goal(
            "ended",
            json!({ "status": "completed", "objective": "do it", "criteria": "done", "progress_note": "done" }),
        ),
        call_update_goal(
            "empty",
            json!({ "status": "active", "objective": " ", "criteria": "done" }),
        ),
        set_goal("first", "the first objective"),
        set_goal("second", "another objective"),
        text("STEP_1"),
        read_notes("read-1"),
        text("STEP_2"),
    ]);
    let fixture = fixture_with("goal-plain-refusals", &server);
    fixture.configure_key("goal.max_turns", "2");
    let shown = run(&fixture, REQUEST);
    for (call, reason) in [
        ("no-criteria", "criteria that can be checked"),
        ("ended", "needs status active"),
        ("empty", "objective must not be empty"),
        ("second", "a goal is already active"),
    ] {
        let answer = tool_output(&server, call);
        assert!(answer.contains(reason), "{call}: {answer}");
    }
    assert!(shown.contains("Goal paused after 2 turns"), "{shown}");
    assert_eq!(shown.matches("Goal started").count(), 1, "{shown}");
    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 8);
    assert!(last_message(&requests[6]).contains("the first objective"));
    assert_eq!(stored_status(&fixture), ["paused"]);
}

#[test]
fn a_subagent_cannot_set_a_goal() {
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "delegate".to_owned(),
                name: "subagent".to_owned(),
                args: json!({ "agent": "explore", "task": "keep going until the tests pass", "description": "tests" }),
            },
            set_goal("child-goal", "the tests pass"),
            text("CHILD_REPORT"),
            text("ALL_DONE"),
        ],
        "ALLOW",
    );
    let fixture = fixture_with("goal-plain-subagent", &server);
    let shown = run(&fixture, "ask a subagent");
    assert!(!shown.contains("Goal started"), "{shown}");
    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 4, "{shown}");
    assert!(request_tool_names(&requests[0]).contains(&"update_goal".to_owned()));
    let of_the_child = request_tool_names(&requests[1]);
    assert!(
        !of_the_child.iter().any(|name| name.contains("goal")),
        "{of_the_child:?}"
    );
    assert!(last_message(&requests[3]).contains("CHILD_REPORT"));
    assert!(stored_status(&fixture).is_empty());
}
