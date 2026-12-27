use lh_e2e::mock_llm::MockLlmServer;
use lh_e2e::pty::{Pty, submit_prompt, wait_for, wait_for_screen, wait_for_visible};

use super::{fixture_with, open, reopen, text, wait_for_end_of_turn};

fn clear_field(pty: &mut Pty) {
    pty.write(&"\x7f".repeat(120)).unwrap();
}

fn paste(pty: &mut Pty, pasted: &str) {
    pty.write(&format!("\x1b[200~{pasted}\x1b[201~")).unwrap();
}

#[test]
fn a_message_may_start_with_a_path_or_a_file_name() {
    let server = MockLlmServer::start_texts(vec![text("PATH_READ"), text("NAME_READ")]);
    let fixture = fixture_with("leading-path", &server);
    let mut pty = open(&fixture, 100, 30);
    submit_prompt(&mut pty, "/etc/hosts has a wrong line", "PATH_READ");
    submit_prompt(&mut pty, "/readme.md is out of date", "NAME_READ");
    let sent = server.recorded_requests().join("\n");
    assert!(sent.contains("/etc/hosts has a wrong line"), "{sent}");
    assert!(sent.contains("/readme.md is out of date"), "{sent}");
}

#[test]
fn a_command_that_cannot_run_comes_back_with_its_text() {
    let server = MockLlmServer::start_texts(Vec::new());
    let fixture = fixture_with("returned-command", &server);
    let mut pty = open(&fixture, 100, 30);
    for (typed, reason) in [
        ("/serch the whole text", "unknown command /serch"),
        ("/resume no-such-session", "no-such-session"),
    ] {
        pty.write(&format!("{typed}\r")).unwrap();
        let refused = wait_for(&mut pty, reason);
        assert!(refused.contains(typed), "{refused}");
        clear_field(&mut pty);
        wait_for_screen(
            &mut pty,
            |screen| !screen.contains(typed),
            "the field is empty again",
        );
    }
    assert_eq!(server.request_count(), 0);
}

#[test]
fn a_long_paste_behind_a_command_arrives_whole() {
    let server = MockLlmServer::start_texts(vec![text("ASIDE_READ")]);
    let fixture = fixture_with("pasted-command", &server);
    let mut pty = open(&fixture, 100, 30);
    let pasted = (1..=30)
        .map(|line| format!("pasted line {line}."))
        .collect::<Vec<_>>()
        .join("\n");
    pty.write("/btw ").unwrap();
    paste(&mut pty, &pasted);
    pty.write("\r").unwrap();
    wait_for(&mut pty, "ASIDE_READ");
    let sent = server.recorded_requests().join("\n");
    for line in ["pasted line 1.", "pasted line 17.", "pasted line 30."] {
        assert!(sent.contains(line), "{line} is missing in {sent}");
    }
}

#[test]
fn earlier_messages_are_offered_again_after_reopening() {
    let server = MockLlmServer::start_texts(vec![text("ONE_READ"), text("TWO_READ")]);
    let fixture = fixture_with("earlier-messages", &server);
    let mut pty = open(&fixture, 100, 30);
    submit_prompt(&mut pty, "the older message", "ONE_READ");
    paste(&mut pty, "upper line\nlower line");
    pty.write("\r").unwrap();
    wait_for_end_of_turn(&mut pty, "TWO_READ");
    drop(pty);

    let mut pty = reopen(&fixture, 100, 30);
    wait_for(&mut pty, "TWO_READ");
    let count = |screen: &str, line: &str| screen.matches(line).count();
    pty.write("\x1b[A").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| count(screen, "upper line") == 2 && count(screen, "lower line") == 2,
        "the newest message with both lines",
    );
    pty.write("\x1b[A\x1b[A").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| count(screen, "the older message") == 3 && count(screen, "upper line") == 1,
        "the message before it",
    );
    pty.write("\x1b[B").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| count(screen, "the older message") == 2 && count(screen, "lower line") == 2,
        "the newer one again",
    );
}

#[test]
fn an_error_stays_until_the_next_key() {
    let server = MockLlmServer::start_texts(Vec::new());
    let fixture = fixture_with("lasting-error", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("/nothing-like-this\r").unwrap();
    let error = "unknown command /nothing-like-this";
    wait_for(&mut pty, error);
    pty.read_for(std::time::Duration::from_secs(9));
    wait_for_visible(&mut pty, error);
    pty.write("x").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains(error),
        "the error goes with the next key",
    );
}

#[test]
fn a_long_paste_is_one_element_in_the_message() {
    let server = MockLlmServer::start_texts(vec![text("PASTES_READ")]);
    let fixture = fixture_with("paste-element", &server);
    let mut pty = open(&fixture, 100, 30);
    let lines_of = |name: &str| {
        (1..=12)
            .map(|line| format!("{name} {line}."))
            .collect::<Vec<_>>()
            .join("\n")
    };
    pty.write("start").unwrap();
    paste(&mut pty, &lines_of("first"));
    paste(&mut pty, &lines_of("second"));
    pty.write("end").unwrap();
    wait_for_visible(&mut pty, "start[Pasted 12 lines][Pasted 12 lines]end");
    pty.write("\x1b[D\x1b[D\x1b[D\x1b[D|").unwrap();
    wait_for_visible(&mut pty, "start[Pasted 12 lines]|[Pasted 12 lines]end");
    pty.write("\x7f\x7f").unwrap();
    wait_for_visible(&mut pty, "start[Pasted 12 lines]end");
    paste(&mut pty, &lines_of("third"));
    wait_for_visible(&mut pty, "start[Pasted 12 lines][Pasted 12 lines]end");
    pty.write("\x1b[3~").unwrap();
    wait_for_visible(&mut pty, "start[Pasted 12 lines]end");
    pty.write(" [Pasted 12 lines] \r").unwrap();
    wait_for(&mut pty, "PASTES_READ");
    let sent = server.recorded_requests().join("\n");
    assert!(sent.contains("startthird 1."), "{sent}");
    assert!(sent.contains("third 12. [Pasted 12 lines] end"), "{sent}");
    assert!(!sent.contains("first 1."), "{sent}");
    assert!(!sent.contains("second 1."), "{sent}");
}
