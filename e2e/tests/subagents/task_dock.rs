use std::time::Duration;

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{Pty, mouse_click, text_position, wait_for, wait_for_screen};
use serde_json::json;

fn spawn_child(background: bool) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: "spawn-dock".to_owned(),
        name: "subagent".to_owned(),
        args: json!({
            "action": "spawn",
            "agent": "explore",
            "task": "look around",
            "description": "dock child",
            "background": background
        }),
    }
}

fn text(reply: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: reply.to_owned(),
        delay_ms: 0,
    }
}

fn click_text(pty: &mut Pty, needle: &str) {
    let screen = wait_for(pty, needle);
    let (x, y) = text_position(&screen, needle).unwrap();
    mouse_click(pty, x + 1, y);
}

fn fixture_with(tag: &str, server: &MockLlmServer) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_scoped_value("approval.mode", "yolo", WriteScope::Project);
    fixture
}

#[test]
fn clicking_the_dock_actions_does_what_their_labels_say() {
    let server = MockLlmServer::start_texts(vec![
        spawn_child(false),
        MockTurnReply::Status {
            status: 400,
            content_type: "application/json",
            body: "{\"error\":{\"message\":\"child request refused\"}}".to_owned(),
        },
        text("parent saw the failure"),
        MockTurnReply::Hold,
    ]);
    let fixture = fixture_with("subagent-dock-click", &server);
    let mut pty = fixture.spawn_tui(120, 32);
    wait_for(&mut pty, "Quick Start");
    pty.write("delegate\r").unwrap();
    wait_for(&mut pty, "parent saw the failure");

    click_text(&mut pty, "↓ tasks");
    click_text(&mut pty, "esc back");
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("esc back"),
        "dock loses focus after clicking return",
    );

    click_text(&mut pty, "↓ tasks");
    click_text(&mut pty, "r resume");
    server.wait_for_requests(4, Duration::from_secs(8));
    let resumed = server.captured_requests().pop().unwrap();
    assert!(
        resumed.contains("Previous execution stopped unexpectedly"),
        "{resumed}"
    );
    wait_for(&mut pty, "explore #2");
    server.release_holds();
}

fn child_state(fixture: &TestFixture) -> String {
    let session = fixture
        .sessions_dir()
        .join(format!("{}.db", parent_session_id(fixture)));
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(query_strings(
            &session,
            "SELECT state || '|' || resumable FROM child_run",
        ))
        .join(",")
}

fn parent_session_id(fixture: &TestFixture) -> String {
    fixture
        .session_ids()
        .into_iter()
        .find(|id| !id.starts_with("c-"))
        .unwrap()
}

#[test]
fn cancelling_a_background_child_in_the_dock_stops_it_and_tells_the_parent() {
    let server = MockLlmServer::start_texts(vec![
        spawn_child(true),
        MockTurnReply::Hold,
        MockTurnReply::Hold,
        text("understood"),
    ]);
    let fixture = fixture_with("subagent-dock-cancel", &server);
    let mut pty = fixture.spawn_tui(120, 32);
    wait_for(&mut pty, "Quick Start");
    pty.write("delegate\r").unwrap();
    server.wait_for_requests(3, Duration::from_secs(8));
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("esc stop"),
        "parent turn interrupted",
    );

    pty.write("\x1b[B").unwrap();
    let dock = wait_for(&mut pty, "x stop");
    assert!(dock.contains("running"), "{dock}");
    pty.write("x").unwrap();
    wait_for(&mut pty, "dock child  interrupted");
    wait_for(&mut pty, "r resume");
    assert_eq!(child_state(&fixture), "interrupted|1");

    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("esc back"),
        "dock closed",
    );
    pty.write("continue without it\r").unwrap();
    wait_for(&mut pty, "understood");
    let request = server.captured_requests().pop().unwrap();
    assert!(
        request.contains("cancelled by the user: dock child"),
        "{request}"
    );
    assert!(request.contains("action=\\\"resume\\\""), "{request}");
    server.release_holds();
}

#[test]
fn long_failure_reason_wraps_in_the_dock_and_is_complete_in_the_child_view() {
    let reason = format!(
        "FIRST_WORDS {} MIDDLE_WORDS {} LAST_WORDS",
        "of the refusal ".repeat(4),
        "with more detail ".repeat(12)
    );
    let server = MockLlmServer::start_texts(vec![
        spawn_child(false),
        MockTurnReply::Status {
            status: 400,
            content_type: "application/json",
            body: json!({ "error": { "message": reason } }).to_string(),
        },
        text("parent saw the failure"),
    ]);
    let fixture = fixture_with("subagent-dock-detail", &server);
    let mut pty = fixture.spawn_tui(120, 32);
    wait_for(&mut pty, "Quick Start");
    pty.write("delegate\r").unwrap();
    wait_for(&mut pty, "parent saw the failure");
    pty.write("\x1b[B").unwrap();
    let dock = wait_for(&mut pty, "r resume");
    let rows: Vec<&str> = dock
        .lines()
        .skip_while(|row| !row.contains("Tasks · 1 failed"))
        .collect();
    let first = rows
        .iter()
        .position(|row| row.contains("FIRST_WORDS"))
        .unwrap();
    let second = rows[first + 1].trim_end();
    assert!(
        second.contains("MIDDLE_WORDS") && second.ends_with('…'),
        "{dock}"
    );
    assert!(rows[first + 2].contains("esc back"), "{dock}");

    pty.write("\r").unwrap();
    let child = wait_for(&mut pty, "explore failed:");
    assert!(child.contains("LAST_WORDS"), "{child}");
}

#[test]
fn a_running_subagent_is_shown_as_running_and_not_as_interrupted() {
    let part = || MockTurnReply::GatedPartialText {
        prefix: "PART_OF_AN_ANSWER".to_owned(),
    };
    let server = MockLlmServer::start_texts(vec![spawn_child(true), part(), part()]);
    let fixture = fixture_with("subagent-running-view", &server);
    let mut pty = fixture.spawn_tui(120, 32);
    wait_for(&mut pty, "Quick Start");
    pty.write("delegate\r").unwrap();
    server.wait_for_requests(3, Duration::from_secs(8));
    wait_for(&mut pty, "Tasks · 1 running");
    pty.write("\x1b[B").unwrap();
    wait_for(&mut pty, "enter open");
    pty.write("\r").unwrap();
    let child = wait_for_screen(
        &mut pty,
        |screen| screen.contains("read-only") && screen.contains("PART_OF_AN_ANSWER"),
        "the unfinished answer of the subagent",
    );
    assert!(child.contains("running"), "{child}");
    assert!(!child.contains("interrupted"), "{child}");

    server.release_holds();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("PART_OF_AN_ANSWER") && !screen.contains("running"),
        "the finished subagent",
    );
}

#[test]
fn background_commands_are_stopped_in_the_dock_and_the_model_is_told() {
    let start = |call_id: &str, seconds: u32| MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "bash".to_owned(),
        args: json!({
            "command": format!("echo ready; sleep {seconds}"),
            "description": format!("wait {seconds}"),
            "disposition": "background",
        }),
    };
    let server = MockLlmServer::start_texts(vec![
        start("first", 301),
        start("second", 302),
        text("BOTH_STARTED"),
        text("FIRST_GONE"),
        text("SECOND_GONE"),
    ]);
    let fixture = fixture_with("command-dock-stop", &server);
    fixture.configure_scoped_value("bash.background.max_concurrent", "1", WriteScope::Project);
    let mut pty = fixture.spawn_tui(120, 32);
    wait_for(&mut pty, "Quick Start");
    pty.write("start both\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("BOTH_STARTED") && !screen.contains("esc stop"),
        "the turn ended",
    );
    for command in ["/fork", "/new"] {
        pty.write(&format!("{command}\r")).unwrap();
        wait_for_screen(
            &mut pty,
            |screen| {
                screen.contains(command)
                    && screen.contains("still running: 1 · enter again stops them")
            },
            "the question before leaving",
        );
        pty.write(&"\x7f".repeat(8)).unwrap();
        wait_for_screen(
            &mut pty,
            |screen| !screen.contains("enter again stops them"),
            "the question is gone",
        );
    }
    assert_eq!(fixture.session_ids().len(), 1);

    pty.write("\x1b[B").unwrap();
    wait_for(&mut pty, "x stop");
    pty.write("\x1b[Bx").unwrap();
    wait_for(&mut pty, "FIRST_GONE");
    let told = server.captured_requests().pop().unwrap();
    assert!(told.contains("was stopped by the user: wait 302"), "{told}");

    click_text(&mut pty, "x stop");
    let ended = wait_for_screen(
        &mut pty,
        |screen| screen.contains("SECOND_GONE") && !screen.contains("Tasks ("),
        "no command is left",
    );
    assert!(
        ended.contains("Background task was stopped by the user: wait 301"),
        "{ended}"
    );
    let told = server.captured_requests().pop().unwrap();
    assert!(told.contains("was stopped by the user: wait 301"), "{told}");
}
