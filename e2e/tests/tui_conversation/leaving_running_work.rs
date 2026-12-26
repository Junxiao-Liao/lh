use std::time::Duration;

use lh_e2e::fixtures::wait_for_new_session_id;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{status_line, wait_for, wait_for_screen};
use serde_json::json;

use super::{fixture_with, open, text, tool_call, wait_for_end_of_turn};

const STOPS_THE_TURN: &str = "enter again stops the running turn";

fn held_after(prefix: &str) -> MockTurnReply {
    MockTurnReply::GatedPartialText {
        prefix: prefix.to_owned(),
    }
}

#[test]
fn a_second_enter_stops_the_turn_and_starts_over() {
    let server = MockLlmServer::start_texts(vec![held_after("HALF_DONE"), text("FRESH_ANSWER")]);
    let fixture = fixture_with("leave-turn", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("a long question\r").unwrap();
    wait_for(&mut pty, "HALF_DONE");
    pty.write("/new\r").unwrap();
    let asked = wait_for(&mut pty, STOPS_THE_TURN);
    assert!(status_line(&asked).contains("running"), "{asked}");
    assert!(asked.contains("/new"), "{asked}");
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("HALF_DONE") && !status_line(screen).contains("running"),
        "an empty session",
    );
    pty.write("another question\r").unwrap();
    wait_for_end_of_turn(&mut pty, "FRESH_ANSWER");
}

#[test]
fn another_key_takes_the_question_back() {
    let server = MockLlmServer::start_texts(vec![held_after("HALF_DONE")]);
    let fixture = fixture_with("stay-in-turn", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("a long question\r").unwrap();
    wait_for(&mut pty, "HALF_DONE");
    pty.write("/new\r").unwrap();
    wait_for(&mut pty, STOPS_THE_TURN);
    pty.write(" ").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains(STOPS_THE_TURN),
        "the question is taken back",
    );
    pty.write("\x7f\r").unwrap();
    pty.read_for(Duration::from_millis(500));
    let still_there = wait_for(&mut pty, STOPS_THE_TURN);
    assert!(still_there.contains("HALF_DONE"), "{still_there}");
    assert!(
        status_line(&still_there).contains("running"),
        "{still_there}"
    );
}

#[test]
fn a_second_enter_stops_the_turn_and_copies_what_is_there() {
    let server = MockLlmServer::start_texts(vec![
        text("FIRST_ANSWER"),
        held_after("HALF_DONE"),
        text("ANSWER_IN_THE_COPY"),
    ]);
    let fixture = fixture_with("copy-turn", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("a short question\r").unwrap();
    wait_for_end_of_turn(&mut pty, "FIRST_ANSWER");
    pty.write("a long question\r").unwrap();
    wait_for(&mut pty, "HALF_DONE");
    let before = fixture.session_ids();
    pty.write("/fork\r").unwrap();
    wait_for(&mut pty, STOPS_THE_TURN);
    assert_eq!(fixture.session_ids(), before);
    pty.write("\r").unwrap();
    wait_for_new_session_id(&fixture, &before);
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("copy: a short question") && screen.contains("FIRST_ANSWER"),
        "the copy with what was answered",
    );
    pty.write("go on here\r").unwrap();
    wait_for_end_of_turn(&mut pty, "ANSWER_IN_THE_COPY");
}

#[test]
fn a_command_in_the_background_survives_a_change_of_provider() {
    let first = MockLlmServer::start_texts(vec![
        tool_call(
            "wait",
            "bash",
            json!({ "command": "echo ready; sleep 300", "description": "wait 300", "disposition": "background" }),
        ),
        text("IT_RUNS"),
    ]);
    let second = MockLlmServer::start_texts(vec![text("ANSWER_OF_THE_OTHER")]);
    let fixture = fixture_with("other-provider", &first);
    fixture.install_provider(
        "otherprov",
        "other",
        &second.base_url(),
        "[[provider.models]]\nid = \"m9\"\ncontext_window = 32768\ninput_image = false\n",
        None,
    );
    let mut pty = open(&fixture, 120, 32);
    let has_answered = |screen: &str, answer: &str| {
        screen.contains(answer)
            && !screen.contains("esc stop")
            && screen.contains("Tasks · 1 running")
    };
    pty.write("start it\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| has_answered(screen, "IT_RUNS"),
        "the command runs in the background",
    );
    pty.write("/model other/m9\r").unwrap();
    wait_for(&mut pty, "model · Primary");
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("yolo · m9"),
        "the other model",
    );
    pty.write("who answers\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| has_answered(screen, "ANSWER_OF_THE_OTHER"),
        "the other provider answers while the command still runs",
    );
}

#[test]
fn the_session_list_asks_before_it_leaves_and_returns_to_the_running_turn() {
    let server = MockLlmServer::start_texts(vec![text("OLD_ANSWER"), held_after("HALF_DONE")]);
    let fixture = fixture_with("list-while-running", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("an old question\r").unwrap();
    wait_for_end_of_turn(&mut pty, "OLD_ANSWER");
    pty.write("/new\r").unwrap();
    wait_for(&mut pty, "Quick Start");
    pty.write("a long question\r").unwrap();
    wait_for(&mut pty, "HALF_DONE");

    pty.write("/resume\r").unwrap();
    wait_for(&mut pty, "an old question");
    pty.write("\r").unwrap();
    let running = wait_for_screen(
        &mut pty,
        |screen| screen.contains("HALF_DONE") && status_line(screen).contains("running"),
        "the running turn again",
    );
    assert!(!running.contains("interrupted"), "{running}");

    pty.write("/resume\r").unwrap();
    wait_for(&mut pty, "an old question");
    pty.write("\x1b[B\r").unwrap();
    let asked = wait_for(&mut pty, STOPS_THE_TURN);
    assert!(asked.contains("an old question"), "{asked}");
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("OLD_ANSWER") && !screen.contains("HALF_DONE"),
        "the chosen session",
    );
}
