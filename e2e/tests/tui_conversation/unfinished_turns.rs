use std::time::Duration;

use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{line_containing, wait_for, wait_for_screen};
use serde_json::json;

use super::{fixture_with, open, reopen, text, tool_call, wait_for_end_of_turn};

fn assert_marked_as_interrupted(screen: &str) {
    let rows = screen.lines().map(str::trim_end).collect::<Vec<_>>();
    let answer = rows
        .iter()
        .position(|row| *row == "PART_OF_AN_ANSWER")
        .unwrap_or_else(|| panic!("{screen}"));
    assert_eq!(rows[answer + 1], "■ interrupted", "{screen}");
}

#[test]
fn an_answer_stopped_with_esc_stays_and_looks_the_same_after_a_resume() {
    let server = MockLlmServer::start_texts(vec![MockTurnReply::GatedPartialText {
        prefix: "PART_OF_AN_ANSWER".to_owned(),
    }]);
    let fixture = fixture_with("stopped-answer", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("question\r").unwrap();
    wait_for(&mut pty, "PART_OF_AN_ANSWER");
    pty.write("\x1b").unwrap();
    assert_marked_as_interrupted(&wait_for(&mut pty, "■ interrupted"));
    pty.read_for(Duration::from_millis(500));
    let stopped = pty.screen_text();
    assert!(!stopped.contains("interrupting"), "{stopped}");

    drop(pty);
    server.release_holds();
    let mut pty = reopen(&fixture, 100, 30);
    assert_marked_as_interrupted(&wait_for(&mut pty, "■ interrupted"));
}

#[test]
fn an_answer_stays_in_one_piece_when_a_plan_appears_meanwhile() {
    let server = MockLlmServer::start_texts(vec![MockTurnReply::GatedPartialText {
        prefix: "PART_OF_AN_ANSWER".to_owned(),
    }]);
    let fixture = fixture_with("one-piece-answer", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("question\r").unwrap();
    wait_for(&mut pty, "PART_OF_AN_ANSWER");
    pty.write("/plan\r").unwrap();
    wait_for(&mut pty, "Session Plan");
    pty.write("acheck the notes\r").unwrap();
    wait_for(&mut pty, "plan - 0/1");
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("plan - 0/1") && !screen.contains("Session Plan"),
        "the plan in the conversation",
    );
    server.release_holds();
    let answered = wait_for_end_of_turn(&mut pty, "PART_OF_AN_ANSWER");
    assert_eq!(
        answered.matches("PART_OF_AN_ANSWER").count(),
        1,
        "{answered}"
    );
}

#[test]
fn a_refused_sign_in_is_an_error_that_names_the_way_out() {
    let server = MockLlmServer::start_texts(vec![MockTurnReply::Status {
        status: 401,
        content_type: "application/json",
        body: json!({ "error": { "message": "bad key" } }).to_string(),
    }]);
    let fixture = fixture_with("refused-sign-in", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("question\r").unwrap();
    let failed = wait_for(&mut pty, "bad key");
    let error = line_containing(&failed, "bad key").unwrap();
    assert!(error.contains('✗'), "{failed}");
    let way_out = line_containing(&failed, "/login").unwrap();
    assert!(!way_out.contains('✗'), "{failed}");
}

#[test]
fn a_turn_that_starts_by_itself_counts_its_time() {
    let server = MockLlmServer::start_texts(vec![
        tool_call(
            "job",
            "bash",
            json!({ "command": "sleep 1; echo done", "disposition": "background" }),
        ),
        text("STARTED"),
        tool_call("look", "bash", json!({ "command": "sleep 4" })),
        text("LOOKED"),
    ]);
    let fixture = fixture_with("own-turn", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("start the job\r").unwrap();
    wait_for(&mut pty, "bash sleep 4");
    wait_for(&mut pty, "running 2s");
}
