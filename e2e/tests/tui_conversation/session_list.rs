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
        |screen| screen.contains("lh › resume") && screen.contains("short one"),
        "the list of sessions",
    );
    assert_eq!(list.matches(long).count(), 1, "{list}");
    assert_eq!(list.matches("short one").count(), 1, "{list}");
    let detail_column = |title: &str, detail: &str| {
        let row = line_containing(&list, title).unwrap();
        row.split_once(detail)
            .map(|(before, _)| before.chars().count())
    };
    assert!(detail_column(long, "now ·").is_some(), "{list}");
    assert_eq!(
        detail_column(long, "now ·"),
        detail_column("short one", "● open"),
        "{list}"
    );
}

#[test]
fn the_header_keeps_the_stored_title_in_every_view_of_a_session() {
    let server = MockLlmServer::start_texts(vec![
        text("FIRST_DONE"),
        text("SECOND_DONE"),
        text("THIRD_DONE"),
    ]);
    let fixture = fixture_with("header-title", &server);
    let title = "explain why the parser drops quoted arguments at the end";
    let is_titled = |screen: &str, expected: &str| {
        screen
            .lines()
            .next()
            .is_some_and(|header| header.contains(expected))
    };
    let mut pty = open(&fixture, 120, 30);
    pty.write(&format!("{title}\r")).unwrap();
    let first = wait_for_end_of_turn(&mut pty, "FIRST_DONE");
    assert!(is_titled(&first, title), "{first}");
    pty.write("/fork\r").unwrap();
    let copy_title = format!("copy: {title}");
    wait_for_screen(
        &mut pty,
        |screen| is_titled(screen, &copy_title),
        "the copy names itself",
    );
    pty.write("next question\r").unwrap();
    wait_for_end_of_turn(&mut pty, "SECOND_DONE");

    pty.write("/tree\r").unwrap();
    wait_for(&mut pty, "lh › tree");
    pty.write("\x1b[H\r").unwrap();
    let rewound = wait_for(&mut pty, "rewound to the start of the conversation");
    assert!(is_titled(&rewound, &copy_title), "{rewound}");
    pty.write("\x15another question\r").unwrap();
    let third = wait_for_end_of_turn(&mut pty, "THIRD_DONE");
    assert!(is_titled(&third, &copy_title), "{third}");

    let copy = fixture
        .session_ids()
        .into_iter()
        .find(|id| {
            fixture
                .try_snapshot_session(id)
                .is_ok_and(|session| session.metadata.title.as_deref() == Some(&copy_title))
        })
        .unwrap();
    let mut reader = fixture.spawn_tui_with_args(&["resume", &copy], &[], 120, 30);
    let read_only = wait_for(&mut reader, "THIRD_DONE");
    assert!(read_only.contains("read-only"), "{read_only}");
    assert!(is_titled(&read_only, &copy_title), "{read_only}");
}

#[test]
fn a_title_made_from_a_long_prompt_ends_at_a_word_and_says_that_it_is_cut() {
    let server = MockLlmServer::start_texts(vec![text("ANSWERED")]);
    let fixture = fixture_with("long-title", &server);
    let first_line = "please find out why the parser drops quoted arguments at the end of a long command line and repair it quickly";
    let mut pty = open(&fixture, 160, 30);
    pty.write(&format!("\x1b[200~{first_line}\nsecond line\x1b[201~"))
        .unwrap();
    wait_for(&mut pty, "second line");
    pty.write("\r").unwrap();
    wait_for_end_of_turn(&mut pty, "ANSWERED");
    let title = fixture
        .session_ids()
        .iter()
        .find_map(|id| fixture.try_snapshot_session(id).ok()?.metadata.title)
        .unwrap();
    assert!(
        title.ends_with(" of a long command line and repair…"),
        "{title}"
    );

    pty.write("/new\r").unwrap();
    wait_for(&mut pty, "Quick Start");
    pty.write("/resume\r").unwrap();
    let list = wait_for(&mut pty, "lh › resume");
    assert!(list.contains(first_line), "{list}");
}
