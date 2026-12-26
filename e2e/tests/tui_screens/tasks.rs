use std::time::Duration;

use crate::{CTRL_C, DOWN, END, ESC, HOME, press};
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{line_containing, wait_for, wait_for_screen};
use serde_json::json;

fn command_that_prints_and_waits() -> &'static str {
    if cfg!(windows) {
        "1..40 | ForEach-Object { \"early $_ line\" }; while (-not (Test-Path 'go.txt')) { Start-Sleep -Milliseconds 100 }; 'LATE_LINE'; while (-not (Test-Path 'end.txt')) { Start-Sleep -Milliseconds 100 }"
    } else {
        "for n in $(seq 1 40); do echo early $n line; done; while [ ! -e go.txt ]; do sleep 0.1; done; echo LATE_LINE; while [ ! -e end.txt ]; do sleep 0.1; done"
    }
}

#[test]
fn the_output_of_a_running_command_follows_its_end_and_quitting_names_it() {
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "job".to_owned(),
            name: "bash".to_owned(),
            args: json!({
                "command": command_that_prints_and_waits(),
                "description": "Long job",
                "disposition": "background",
            }),
        },
        MockTurnReply::Text {
            text: "STARTED".to_owned(),
            delay_ms: 0,
        },
        MockTurnReply::Text {
            text: "FINISHED".to_owned(),
            delay_ms: 0,
        },
    ]);
    let fixture = TestFixture::new("screens-output");
    fixture.configured_mock_server(&server.base_url());
    fixture.configure_key("approval.mode", "yolo");
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "start it\r");
    wait_for_screen(
        &mut pty,
        |s| s.contains("STARTED") && s.contains("Tasks · 1 running") && !s.contains("esc stop"),
        "the command runs in the background",
    );
    press(&mut pty, DOWN);
    wait_for(&mut pty, "enter output · x stop · esc back");
    press(&mut pty, "\r");
    let opened = wait_for(&mut pty, "early 40 line");
    assert!(opened.contains("lh › background command"), "{opened}");
    assert!(
        line_containing(&opened, "lh ›").is_some_and(|title| title.contains("running · ")),
        "{opened}"
    );
    press(&mut pty, HOME);
    let top = wait_for(&mut pty, "early 1 line");
    assert!(top.contains("Long job"), "{top}");
    std::fs::write(fixture.root.join("go.txt"), "").unwrap();
    pty.read_for(Duration::from_millis(1_500));
    assert!(pty.screen_text().contains("early 1 line"));
    press(&mut pty, END);
    wait_for(&mut pty, "LATE_LINE");

    press(&mut pty, ESC);
    wait_for(&mut pty, "enter output");
    press(&mut pty, ESC);
    wait_for(&mut pty, "↓ tasks");
    press(&mut pty, CTRL_C);
    wait_for(&mut pty, "still running: 1 · ctrl+c again to stop and quit");
    std::fs::write(fixture.root.join("end.txt"), "").unwrap();
    wait_for_screen(
        &mut pty,
        |s| s.contains("FINISHED") && !s.contains("↓ tasks"),
        "a finished command leaves the list",
    );
}

#[test]
fn only_a_timeout_that_the_model_names_ends_a_running_command() {
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "watcher".to_owned(),
            name: "bash".to_owned(),
            args: json!({ "command": "sleep 30", "disposition": "monitor", "timeout": 1 }),
        },
        MockTurnReply::Text {
            text: "STARTED".to_owned(),
            delay_ms: 0,
        },
        MockTurnReply::Text {
            text: "ENDED".to_owned(),
            delay_ms: 0,
        },
    ]);
    let fixture = TestFixture::new("screens-timeout");
    fixture.configured_mock_server(&server.base_url());
    fixture.configure_key("approval.mode", "yolo");
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    press(&mut pty, "watch it\r");
    let ended = wait_for(&mut pty, "ENDED");
    assert!(ended.contains("Monitor timed out after 1s"), "{ended}");
}
