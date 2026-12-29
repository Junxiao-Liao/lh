use std::time::Duration;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, request_tool_names};
use lh_e2e::pty::{Pty, wait_for, wait_for_screen};
use serde_json::json;

const WAITS_FOR_WORK: &str = "applies when the running work finishes";

fn wait_for_file_command(go: &str, finished: &str) -> String {
    if cfg!(windows) {
        format!(
            "while (-not (Test-Path '{go}')) {{ Start-Sleep -Milliseconds 100 }}; New-Item -ItemType File -Path '{finished}' -Force | Out-Null"
        )
    } else {
        format!("while [ ! -e {go} ]; do sleep 0.1; done; touch {finished}")
    }
}

fn open_extensions_page(pty: &mut Pty) {
    pty.write("/config\r").unwrap();
    wait_for(pty, "› config");
    pty.write("\t\t\t").unwrap();
    wait_for(pty, "Add your own extension");
}

fn turn_off_the_first_extension(pty: &mut Pty) -> String {
    open_extensions_page(pty);
    pty.write("\x1b[C\x1b[H\x1b[B ").unwrap();
    wait_for_screen(
        pty,
        |s| {
            s.contains("(project)")
                && s.lines()
                    .any(|line| line.contains("mockweb") && line.contains("○ off"))
        },
        "the switched off extension",
    )
}

fn close_config(pty: &mut Pty) {
    pty.write("\x1b").unwrap();
    wait_for(pty, "▶ Extensions");
    pty.write("\x1b").unwrap();
    wait_for_screen(pty, |s| !s.contains("› config"), "config closes");
}

fn turn_is_running(screen: &str) -> bool {
    screen
        .lines()
        .any(|line| line.contains("m1") && line.contains("esc stop"))
}

#[test]
fn switching_an_extension_off_during_a_turn_waits_for_the_turn_to_finish() {
    let fixture = TestFixture::new("config-reload-turn");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::GatedPartialText {
            prefix: "FIRST_REPLY".to_owned(),
        },
        MockTurnReply::Text {
            text: "SECOND_REPLY".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configured_mock_server(&server.base_url());
    fixture.install_mock_web_tools();
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("FIRST_PROMPT\r").unwrap();
    wait_for(&mut pty, "FIRST_REPLY");

    let page = turn_off_the_first_extension(&mut pty);
    close_config(&mut pty);
    wait_for_screen(
        &mut pty,
        |s| s.contains("FIRST_REPLY") && turn_is_running(s),
        "the turn is still running",
    );
    assert!(page.contains(WAITS_FOR_WORK), "{page}");
    open_extensions_page(&mut pty);

    server.release_holds();
    wait_for_screen(
        &mut pty,
        |s| s.contains("› config") && s.contains("reloaded"),
        "the settings page reports the reload",
    );
    pty.write("\x1b").unwrap();
    wait_for_screen(&mut pty, |s| !s.contains("› config"), "config closes");
    let finished = pty.screen_text();
    assert!(
        finished.contains("FIRST_REPLY") && !finished.contains("interrupted"),
        "{finished}"
    );
    pty.write("SECOND_PROMPT\r").unwrap();
    wait_for(&mut pty, "SECOND_REPLY");
    let requests = server.captured_json_requests();
    assert!(request_tool_names(&requests[0]).contains(&"mock_search".to_owned()));
    assert!(!request_tool_names(&requests[1]).contains(&"mock_search".to_owned()));
}

#[test]
fn a_background_command_survives_extension_changes_and_reload() {
    let fixture = TestFixture::new("config-reload-background");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "background-1".to_owned(),
            name: "bash".to_owned(),
            args: json!({
                "command": wait_for_file_command("go.txt", "finished.txt"),
                "disposition": "background",
            }),
        },
        MockTurnReply::Text {
            text: "COMMAND_STARTED".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configured_mock_server(&server.base_url());
    fixture.install_mock_web_tools();
    fixture.configure_key("approval.mode", "yolo");
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("START_COMMAND\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("COMMAND_STARTED") && s.contains("Tasks · 1 running") && !turn_is_running(s),
        "the command runs in the background",
    );

    let page = turn_off_the_first_extension(&mut pty);
    close_config(&mut pty);
    wait_for(&mut pty, "COMMAND_STARTED");
    pty.write("/reload\r").unwrap();
    let after_reload = wait_for(&mut pty, "reload");

    let finished = fixture.root.join("finished.txt");
    assert!(!finished.exists());
    std::fs::write(fixture.root.join("go.txt"), "").unwrap();
    pty.wait_for_condition(
        |_| finished.exists(),
        "the background command finishes",
        Duration::from_secs(8),
    )
    .unwrap();
    assert!(page.contains(WAITS_FOR_WORK), "{page}");
    assert!(
        after_reload.contains("extensions reload when the running work finishes"),
        "{after_reload}"
    );
    wait_for(&mut pty, "reloaded");
}

const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

#[test]
fn a_reload_waits_for_a_side_question_that_outlives_the_turn() {
    let fixture = TestFixture::new("config-reload-side");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::Text {
            text: "FIRST_REPLY".to_owned(),
            delay_ms: 2_000,
        },
        MockTurnReply::GatedPartialText {
            prefix: "SIDE_ANSWER".to_owned(),
        },
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("FIRST_PROMPT\r").unwrap();
    server.wait_for_requests(1, Duration::from_secs(5));
    pty.write("/reload\r").unwrap();
    wait_for(&mut pty, "extensions reload when the running work finishes");
    pty.write("/btw SIDE_QUESTION\r").unwrap();
    wait_for(&mut pty, "SIDE_ANSWER");
    pty.read_for(Duration::from_secs(3));
    server.release_holds();
    wait_for_screen(
        &mut pty,
        |s| s.contains("SIDE_ANSWER") && !s.contains(SPINNER),
        "the side question is answered",
    );
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("FIRST_REPLY") && s.contains("reloaded"),
        "the reload after the side question",
    );
}

#[test]
fn typing_goes_on_while_a_slow_extension_is_reloaded() {
    let fixture = TestFixture::new("config-reload-slow");
    let server = MockLlmServer::start_texts(vec![MockTurnReply::Text {
        text: "FIRST_REPLY".to_owned(),
        delay_ms: 0,
    }]);
    fixture.configured_mock_server(&server.base_url());
    let source = fixture.write_extension(
        "slow-ext",
        "name = \"slow\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
        "return {}\n",
    );
    fixture.install_extension(&source, None);
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    let installed = fixture
        .roots()
        .global_extensions_dir()
        .join("slow/main.lua");
    std::fs::write(
        &installed,
        "local sum = 0\nfor step = 1, 100000000 do sum = sum + step % 7 end\nreturn {}\n",
    )
    .unwrap();
    pty.write("/reload\r").unwrap();
    wait_for(&mut pty, "reloading extensions");
    pty.write("TYPED_MEANWHILE").unwrap();
    let typed = wait_for(&mut pty, "TYPED_MEANWHILE");
    assert!(
        typed.contains("reloading extensions") && !typed.contains("reloaded:"),
        "{typed}"
    );
    pty.write("\r").unwrap();
    pty.wait_for_condition(
        |pty| {
            let screen = pty.screen_text();
            screen.contains("FIRST_REPLY") && screen.contains("reloaded:")
        },
        "the answer and then the reload",
        Duration::from_secs(40),
    )
    .unwrap();
}

#[test]
fn an_extension_change_does_not_cancel_a_compaction() {
    let fixture = TestFixture::new("config-reload-compaction");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::Text {
            text: "FIRST_REPLY".to_owned(),
            delay_ms: 0,
        },
        MockTurnReply::Text {
            text: "SUMMARY".to_owned(),
            delay_ms: 4_000,
        },
    ]);
    fixture.configured_mock_server(&server.base_url());
    fixture.install_mock_web_tools();
    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("FIRST_PROMPT\r").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("FIRST_REPLY") && !turn_is_running(s),
        "the first turn is finished",
    );
    pty.write("/compact keep the prompt\r").unwrap();
    server.wait_for_requests(2, Duration::from_secs(5));

    let page = turn_off_the_first_extension(&mut pty);
    assert!(page.contains(WAITS_FOR_WORK), "{page}");
    close_config(&mut pty);
    let compacted = wait_for(&mut pty, "compacted");
    assert!(!compacted.contains("request cancelled"), "{compacted}");
    wait_for(&mut pty, "reloaded");
}
