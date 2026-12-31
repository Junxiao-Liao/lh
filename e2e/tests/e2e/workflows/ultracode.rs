use lh_e2e::fixtures::wait_for_project_config_value;
use lh_e2e::mock_llm::MockLlmServer;
use lh_e2e::pty::{Pty, wait_for, wait_for_screen};

use super::{
    opened_session::text,
    run_screen::{click_text, tui_fixture},
    ultracode_requests::latest_user_message,
};

const HINT: &str = "backspace turns it off";
const BACKSPACE: &str = "\x7f";
const UNDO: &str = "\x1a";

fn underlined(pty: &Pty) -> Vec<String> {
    pty.screen_text()
        .lines()
        .enumerate()
        .map(|(row, line)| {
            let characters: Vec<char> = line.chars().collect();
            pty.underlined_columns(row)
                .into_iter()
                .filter_map(|column| characters.get(column))
                .collect::<String>()
        })
        .filter(|text| !text.is_empty())
        .collect()
}

fn wait_for_highlight(pty: &mut Pty, typed: &str, expected: &[&str]) {
    wait_for(pty, typed);
    for _ in 0..50 {
        if underlined(pty) == expected {
            return;
        }
        pty.read_for(std::time::Duration::from_millis(50));
    }
    panic!(
        "{typed:?}: expected {expected:?} to be highlighted, got {:?} in\n{}",
        underlined(pty),
        pty.screen_text()
    );
}

fn clear(pty: &mut Pty) {
    pty.write("\x03").unwrap();
    wait_for(pty, "input cleared");
}

#[test]
fn backspace_after_the_word_ultracode_makes_it_an_ordinary_word() {
    let server = MockLlmServer::start_texts(vec![text("ordinary answer")]);
    let fixture = tui_fixture("ultracode-dismissed", &server, "manual");
    let mut pty = fixture.spawn_tui(60, 20);
    wait_for(&mut pty, "Quick Start");
    pty.write("Ultracode").unwrap();
    wait_for_highlight(&mut pty, "Ultracode", &["Ultracode"]);
    wait_for(&mut pty, HINT);
    pty.write(" it").unwrap();
    wait_for_highlight(&mut pty, "Ultracode it", &["Ultracode"]);
    assert!(!pty.screen_text().contains(HINT), "{}", pty.screen_text());

    pty.write(&BACKSPACE.repeat(3)).unwrap();
    wait_for(&mut pty, HINT);
    pty.write(BACKSPACE).unwrap();
    wait_for_highlight(&mut pty, "Ultracode", &[]);
    pty.write(UNDO).unwrap();
    wait_for_highlight(&mut pty, "Ultracode", &["Ultracode"]);
    pty.write(BACKSPACE).unwrap();
    wait_for_highlight(&mut pty, "Ultracode", &[]);

    pty.write(BACKSPACE).unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("Ultracod") && !screen.contains("Ultracode"),
        "a second press deletes a letter",
    );
    pty.write("e").unwrap();
    wait_for_highlight(&mut pty, "Ultracode", &["Ultracode"]);
    pty.write(BACKSPACE).unwrap();
    wait_for_highlight(&mut pty, "Ultracode", &[]);
    pty.write(" is what?\r").unwrap();
    wait_for(&mut pty, "ordinary answer");
    assert_eq!(latest_user_message(&server), "Ultracode is what?");
}

#[test]
fn only_the_whole_word_outside_code_paths_and_commands_is_highlighted() {
    let server = MockLlmServer::start_texts(Vec::new());
    let fixture = tui_fixture("ultracode-word", &server, "manual");
    let mut pty = fixture.spawn_tui(100, 24);
    wait_for(&mut pty, "Quick Start");
    let cases: [(&str, &[&str]); 7] = [
        ("fix it, ULTRACODE. then ultracode", &["ULTRACODEultracode"]),
        ("the word `ultracode` in code", &[]),
        ("```lua ultracode and more", &[]),
        ("ultracodes and myultracode", &[]),
        ("open docs/ultracode.md or ultracode.md", &[]),
        ("/goal ultracode the parser", &[]),
        ("a ` tick and ultracode", &["ultracode"]),
    ];
    for (typed, highlighted) in cases {
        pty.write(typed).unwrap();
        wait_for_highlight(&mut pty, typed, highlighted);
        clear(&mut pty);
    }
    let long_paste = "ultracode\n".repeat(12);
    pty.write(&format!("see \x1b[200~{long_paste}\x1b[201~"))
        .unwrap();
    wait_for_highlight(&mut pty, "[Pasted 12 lines]", &[]);
    assert_eq!(server.request_count(), 0);
}

#[test]
fn the_word_ultracode_can_be_switched_off_in_config() {
    let server = MockLlmServer::start_texts(vec![text("ordinary answer")]);
    let fixture = tui_fixture("ultracode-off", &server, "manual");
    let mut pty = fixture.spawn_tui(100, 40);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Word ultracode");
    click_text(&mut pty, "Word ultracode");
    wait_for(&mut pty, "starts workflows for it");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "is an ordinary word");
    pty.write("\x1b[B\r").unwrap();
    wait_for_project_config_value(&fixture, "dynamic_workflows.ultracode_keyword", Some("off"));
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "esc close");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Quick Start");
    pty.write("ultracode it").unwrap();
    wait_for_highlight(&mut pty, "ultracode it", &[]);
    pty.write("\r").unwrap();
    wait_for(&mut pty, "ordinary answer");
    assert_eq!(latest_user_message(&server), "ultracode it");
}
