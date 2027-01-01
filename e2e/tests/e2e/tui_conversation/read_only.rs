use lh_e2e::mock_llm::MockLlmServer;
use lh_e2e::pty::{wait_for, wait_for_screen};

use super::{fixture_with, open, reopen, text, wait_for_end_of_turn};

#[test]
fn a_session_open_in_another_process_can_be_read_and_copied_but_not_continued() {
    let server = MockLlmServer::start_texts(vec![text("FIRST_DONE"), text("COPY_DONE")]);
    let fixture = fixture_with("read-only-session", &server);
    let mut writer = open(&fixture, 100, 30);
    writer.write("first question\r").unwrap();
    wait_for_end_of_turn(&mut writer, "FIRST_DONE");

    let mut reader = reopen(&fixture, 100, 30);
    let shown = wait_for(&mut reader, "FIRST_DONE");
    assert_eq!(shown.matches("[read-only]").count(), 1, "{shown}");
    reader.resize(60, 20).unwrap();
    let narrow = wait_for_screen(
        &mut reader,
        |screen| screen.lines().count() <= 20 && screen.contains("[read-only]"),
        "narrow header keeps [read-only] badge",
    );
    assert_eq!(narrow.matches("[read-only]").count(), 1, "{narrow}");
    reader.resize(100, 30).unwrap();
    wait_for(&mut reader, "FIRST_DONE");
    let commands = [
        ("tree", ""),
        ("plan", ""),
        ("context", ""),
        ("compact", " shortly"),
        ("btw", " what now"),
        ("subtask", " explore look around"),
    ];
    for (command, arguments) in commands {
        reader.write(&format!("/{command}{arguments}\r")).unwrap();
        let refused = wait_for(&mut reader, &format!("/{command} is not available"));
        assert!(refused.contains("FIRST_DONE"), "{refused}");
        let returned = !arguments.is_empty();
        assert_eq!(
            refused.contains(&format!("▶ /{command}{arguments}")),
            returned,
            "{refused}"
        );
        reader.write(&"\x7f".repeat(40)).unwrap();
    }
    reader.write("a long new question\r").unwrap();
    wait_for(&mut reader, "cannot send messages");
    let kept = wait_for(&mut reader, "▶ a long new question");
    assert_eq!(server.request_count(), 1, "{kept}");

    reader.write("\x03/fork\r").unwrap();
    wait_for_screen(
        &mut reader,
        |screen| screen.contains("copy: first question") && !screen.contains("[read-only]"),
        "the copy can be continued",
    );
    reader.write("next question\r").unwrap();
    wait_for_end_of_turn(&mut reader, "COPY_DONE");
}
