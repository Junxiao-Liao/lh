use lh_e2e::mock_llm::{MockLlmServer, request_system_text};
use lh_e2e::pty::{status_line, wait_for, wait_for_screen};

use super::{fixture_with, last_message, open, read_notes, stored_status, text, update_goal};

#[test]
fn a_goal_goes_on_by_itself_until_the_model_says_it_is_reached() {
    let server = MockLlmServer::start_texts(vec![
        read_notes("read-1"),
        text("FIRST_STEP"),
        read_notes("read-2"),
        text("SECOND_STEP"),
        update_goal("completed", "both notes are read"),
        text("ALL_DONE"),
    ]);
    let fixture = fixture_with("goal-completed", &server);
    let mut pty = open(&fixture);
    pty.write("/goal read the notes twice\r").unwrap();
    let screen = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Goal completed") && !screen.contains("running"),
        "the end of the goal",
    );
    assert!(screen.contains("ALL_DONE"), "{screen}");
    assert!(!status_line(&screen).contains("goal"), "{screen}");
    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 6);
    assert!(last_message(&requests[0]).contains("read the notes twice"));
    assert!(last_message(&requests[2]).contains("[goal turn 2/64]"));
    assert!(last_message(&requests[4]).contains("[goal turn 3/64]"));
    for request in &requests {
        assert_eq!(
            request_system_text(request),
            request_system_text(&requests[0])
        );
        assert_eq!(request["tools"], requests[0]["tools"]);
    }
    assert_eq!(stored_status(&fixture), ["completed"]);
}

#[test]
fn a_goal_pauses_after_turns_without_progress_and_can_be_resumed() {
    let server = MockLlmServer::start_texts(vec![
        text("THINKING_1"),
        text("THINKING_2"),
        text("THINKING_3"),
        update_goal("blocked", "a password is needed"),
        text("CANNOT_GO_ON"),
    ]);
    let fixture = fixture_with("goal-idle", &server);
    let mut pty = open(&fixture);
    pty.write("/goal do something hard\r").unwrap();
    wait_for(&mut pty, "Goal paused: 3 turns without progress");
    assert_eq!(server.request_count(), 3);
    pty.write("/goal\r").unwrap();
    wait_for(&mut pty, "Goal paused · turn 3/64");
    pty.write("/goal resume look into notes.txt\r").unwrap();
    wait_for(&mut pty, "Goal blocked: a password is needed");
    let requests = server.recorded_json_requests();
    assert!(last_message(&requests[3]).contains("look into notes.txt"));
    assert_eq!(stored_status(&fixture), ["blocked"]);
}

#[test]
fn a_goal_pauses_at_the_configured_number_of_turns() {
    let server = MockLlmServer::start_texts(vec![
        read_notes("read-1"),
        text("STEP_1"),
        read_notes("read-2"),
        text("STEP_2"),
    ]);
    let fixture = fixture_with("goal-turns", &server);
    fixture.configure_key("goal.max_turns", "2");
    let mut pty = open(&fixture);
    pty.write("/goal never finish\r").unwrap();
    wait_for(&mut pty, "Goal paused after 2 turns");
    assert_eq!(server.request_count(), 4);
    pty.write("/goal clear\r").unwrap();
    wait_for(&mut pty, "Goal cleared");
    assert!(stored_status(&fixture).is_empty());
}
