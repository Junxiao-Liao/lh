use std::fs;

use lh_e2e::{
    fixtures::TestFixture,
    mock_llm::MockLlmServer,
    pty::{wait_for, wait_for_screen},
};

use super::{fixture_with, main_session_id, open, reopen, text, wait_for_end_of_turn};

fn install_changed_extension(fixture: &TestFixture) {
    let source = fixture.write_extension(
        "helper-ext",
        "name = \"helper\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nprimitives = [\"exec\"]\nkinds = [\"tool\"]\n",
        "return {}\n",
    );
    let install = fixture.run_lh(&["install", source.to_str().unwrap(), "-l"]);
    assert!(install.status.success(), "{install:?}");
    let main = fixture
        .project_paths()
        .extensions_directory()
        .join("helper/main.lua");
    fs::write(main, "local changed = true\nreturn {}\n").unwrap();
}

#[test]
fn a_question_that_comes_while_a_session_opens_can_be_seen_and_answered() {
    let server = MockLlmServer::start_texts(vec![text("FIRST_DONE")]);
    let fixture = fixture_with("reopen-question", &server);
    let mut pty = open(&fixture, 120, 30);
    pty.write("the first prompt\r").unwrap();
    wait_for_end_of_turn(&mut pty, "FIRST_DONE");
    drop(pty);
    install_changed_extension(&fixture);

    let mut from_command_line = reopen(&fixture, 120, 30);
    let asked = wait_for(&mut from_command_line, "enter confirm");
    assert!(asked.contains("Trust helper?"), "{asked}");
    from_command_line.write("\x1b").unwrap();
    wait_for(&mut from_command_line, "FIRST_DONE");
    drop(from_command_line);

    let mut from_the_list = open(&fixture, 120, 30);
    from_the_list.write("/resume\r").unwrap();
    wait_for_screen(
        &mut from_the_list,
        |screen| screen.contains("lh › resume") && screen.contains("the first prompt"),
        "the list of sessions",
    );
    from_the_list.write("\r").unwrap();
    let asked = wait_for(&mut from_the_list, "enter confirm");
    assert!(asked.contains("Trust helper?"), "{asked}");
    from_the_list.write("\x1b").unwrap();
    wait_for(&mut from_the_list, "FIRST_DONE");
}

#[test]
fn an_unknown_session_is_refused_and_not_created() {
    let server = MockLlmServer::start_texts(vec![text("FIRST_DONE")]);
    let fixture = fixture_with("reopen-unknown", &server);
    let mut pty = open(&fixture, 120, 30);
    pty.write("the first prompt\r").unwrap();
    wait_for_end_of_turn(&mut pty, "FIRST_DONE");
    let known = main_session_id(&fixture);

    pty.write("/resume nobody\r").unwrap();
    let refused = wait_for(&mut pty, "this project has no session nobody");
    assert!(refused.contains("FIRST_DONE"), "{refused}");

    let mut unknown = fixture.spawn_tui_with_args(&["resume", "nobody"], &[], 120, 30);
    let refused = wait_for(&mut unknown, "this project has no session nobody");
    assert!(!refused.contains("Quick Start"), "{refused}");
    assert_eq!(
        fixture.session_ids().into_iter().collect::<Vec<_>>(),
        [known]
    );
}
