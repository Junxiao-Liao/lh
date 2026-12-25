use lh_e2e::mock_llm::MockLlmServer;
use lh_e2e::pty::{line_containing, wait_for, wait_for_screen};

use super::{fixture_with, open, text, wait_for_end_of_turn};

#[test]
fn the_list_of_sessions_shows_each_title_once_and_in_full() {
    let server = MockLlmServer::start_texts(vec![text("FIRST_DONE"), text("SECOND_DONE")]);
    let fixture = fixture_with("session-list", &server);
    let long = "explain why the parser drops quoted arguments at the end";
    let mut pty = open(&fixture, 120, 30);
    pty.write(&format!("{long}\r")).unwrap();
    wait_for_end_of_turn(&mut pty, "FIRST_DONE");
    pty.write("/new\r").unwrap();
    wait_for(&mut pty, "Quick Start");
    pty.write("short one\r").unwrap();
    wait_for_end_of_turn(&mut pty, "SECOND_DONE");

    pty.write("/resume\r").unwrap();
    let list = wait_for_screen(
        &mut pty,
        |screen| screen.contains("showing 1-2 of 2") && screen.contains(" open "),
        "the list of sessions",
    );
    assert_eq!(list.matches(long).count(), 1, "{list}");
    assert_eq!(list.matches("short one").count(), 1, "{list}");
    let age_column = |title: &str| {
        let row = line_containing(&list, title).unwrap();
        row.split_once("now ·")
            .map(|(before, _)| before.chars().count())
    };
    assert!(age_column(long).is_some(), "{list}");
    assert_eq!(age_column(long), age_column("short one"), "{list}");
}
