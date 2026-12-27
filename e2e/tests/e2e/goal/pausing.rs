use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{status_line, wait_for, wait_for_screen};

use super::{fixture_with, last_message, open, stored_status, text, update_goal};

fn held(prefix: &str) -> MockTurnReply {
    MockTurnReply::GatedPartialText {
        prefix: prefix.to_owned(),
    }
}

#[test]
fn stopping_a_turn_pauses_the_goal_until_it_is_resumed() {
    let server = MockLlmServer::start_texts(vec![
        held("WORKING"),
        text("PLAIN_ANSWER"),
        update_goal("completed", "done"),
        text("REACHED"),
    ]);
    let fixture = fixture_with("goal-stopped", &server);
    let mut pty = open(&fixture);
    pty.write("/goal reach it\r").unwrap();
    let working = wait_for(&mut pty, "WORKING");
    assert!(status_line(&working).contains("goal 1/64"), "{working}");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Goal paused");
    server.release_holds();
    assert_eq!(stored_status(&fixture), ["paused"]);

    pty.write("a plain question\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("PLAIN_ANSWER") && !screen.contains("running"),
        "the plain answer",
    );
    assert_eq!(server.request_count(), 2);

    pty.write("/goal resume\r").unwrap();
    wait_for(&mut pty, "Goal completed");
}

#[test]
fn a_goal_of_a_closed_session_does_not_run_by_itself() {
    let server = MockLlmServer::start_texts(vec![held("WORKING")]);
    let fixture = fixture_with("goal-closed", &server);
    let mut pty = open(&fixture);
    pty.write("/goal reach it\r").unwrap();
    wait_for(&mut pty, "WORKING");
    drop(pty);
    server.release_holds();
    let mut pty = fixture.spawn_tui_with_args(&["resume", "--last"], &[], 120, 36);
    wait_for(&mut pty, "goal started");
    pty.write("/goal\r").unwrap();
    wait_for(&mut pty, "Goal paused · turn 1/64");
    assert_eq!(server.request_count(), 1);
    assert_eq!(stored_status(&fixture), ["paused"]);
}

#[test]
fn a_message_sent_meanwhile_steers_the_goal() {
    let server = MockLlmServer::start_texts(vec![
        held("WORKING"),
        text("STEERED"),
        update_goal("completed", "done"),
        text("REACHED"),
    ]);
    let fixture = fixture_with("goal-steered", &server);
    let mut pty = open(&fixture);
    pty.write("/goal reach it\r").unwrap();
    wait_for(&mut pty, "WORKING");
    pty.write("use the short way\r").unwrap();
    wait_for(&mut pty, "use the short way");
    server.release_holds();
    wait_for(&mut pty, "Goal completed");
    let requests = server.recorded_json_requests();
    assert!(last_message(&requests[1]).contains("use the short way"));
    assert!(last_message(&requests[2]).contains("[goal turn 2/64]"));
}
