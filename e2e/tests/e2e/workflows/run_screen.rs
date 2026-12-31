use std::time::Duration;

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{
    Pty, line_containing, mouse_click, status_line, text_position, wait_for, wait_for_screen,
};
use serde_json::json;

use super::opened_session::text;

const TWO_PHASES: &str = "
local args = ...
phase('look')
local looked = agent{prompt = 'look at ' .. args.path, label = 'first helper'}
phase('check')
local checked = agent{prompt = 'check ' .. looked, label = 'second helper'}
return type(checked) == 'table' and 'check was ' .. checked.status or looked .. ' and ' .. checked";
const PATIENCE: Duration = Duration::from_secs(20);

pub(super) fn call_workflow(name: &str, script: &str) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: "call-workflow".to_owned(),
        name: "dynamic_workflow".to_owned(),
        args: json!({ "name": name, "script": script, "arguments": { "path": "src/a.rs" } }),
    }
}

pub(super) fn tui_fixture(tag: &str, server: &MockLlmServer, approval: &str) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_scoped_value("approval.mode", approval, WriteScope::Project);
    fixture
}

pub(super) fn click_text(pty: &mut Pty, needle: &str) {
    let screen = wait_for(pty, needle);
    let (x, y) = text_position(&screen, needle).unwrap();
    mouse_click(pty, x + 1, y);
}

fn start_two_phases(fixture: &TestFixture, server: &MockLlmServer, cols: u16, rows: u16) -> Pty {
    let mut pty = fixture.spawn_tui(cols, rows);
    wait_for(&mut pty, "Quick Start");
    pty.write("review it\r").unwrap();
    server.wait_for_requests(3, PATIENCE);
    let asked = server.captured_requests().join("\n");
    assert!(asked.contains("look at src/a.rs"), "{asked}");
    wait_for(&mut pty, "two-looks · check  1/2 agents");
    pty
}

#[test]
fn a_running_workflow_is_one_row_that_opens_its_phases_and_agents() {
    let server = MockLlmServer::start_texts(vec![
        call_workflow("two-looks", TWO_PHASES),
        text("seen"),
        MockTurnReply::Hold,
        text("the lead goes on"),
    ]);
    let fixture = tui_fixture("workflow-screen-agent", &server, "yolo");
    let mut pty = start_two_phases(&fixture, &server, 120, 32);
    let screen = pty.screen_text();
    let row = line_containing(&screen, "two-looks · check").unwrap();
    assert!(row.contains("tokens"), "{row}");
    assert!(screen.contains("Tasks · 1 running"), "{screen}");
    assert!(!screen.contains("second helper"), "{screen}");

    pty.write("\x1b[B").unwrap();
    wait_for(&mut pty, "enter open · x stop · esc back");
    pty.write("\r").unwrap();
    let run = wait_for(&mut pty, "check  0/1");
    for shown in ["running · 1/2 agents", "look  1/1", "✓ first helper"] {
        assert!(run.contains(shown), "{shown} is missing:\n{run}");
    }

    pty.write("\x1b[F").unwrap();
    wait_for(&mut pty, "enter open");
    pty.write("\r").unwrap();
    let agent = wait_for(&mut pty, "[read-only]");
    assert!(agent.contains("subagent: second helper"), "{agent}");
    assert!(agent.contains("check seen"), "{agent}");
    pty.write("\x1b").unwrap();
    let run = wait_for(&mut pty, "check  0/1");
    assert!(
        line_containing(&run, "second helper")
            .unwrap()
            .contains('▶'),
        "{run}"
    );

    pty.write("x").unwrap();
    let run = wait_for(&mut pty, "completed · 2/2 agents");
    assert!(
        line_containing(&run, "second helper")
            .unwrap()
            .contains("stopped"),
        "{run}"
    );
    pty.write("\x1b[H").unwrap();
    wait_for(&mut pty, "check was stopped");
    pty.write("\x1b").unwrap();
    let chat = wait_for(&mut pty, "the lead goes on");
    assert!(!chat.contains("Tasks ·"), "{chat}");
    server.release_holds();
}

#[test]
fn a_run_stopped_from_the_dock_is_resumed_and_saved_after_reopening_in_a_small_window() {
    let server = MockLlmServer::start_texts(vec![
        call_workflow("two-looks", TWO_PHASES),
        text("seen"),
        MockTurnReply::Hold,
        text("the lead goes on"),
        text("checked"),
    ]);
    let fixture = tui_fixture("workflow-screen-resume", &server, "yolo");
    let mut pty = start_two_phases(&fixture, &server, 100, 24);
    click_text(&mut pty, "↓ tasks");
    click_text(&mut pty, "x stop");
    let ended = wait_for_screen(
        &mut pty,
        |screen| screen.contains("the lead goes on") && !status_line(screen).contains("running"),
        "the turn has ended",
    );
    assert!(!ended.contains("Tasks ·"), "{ended}");
    drop(pty);
    server.release_holds();

    let mut pty = fixture.spawn_tui_with_args(&["resume", "--last"], &[], 60, 20);
    wait_for(&mut pty, "the lead goes on");
    pty.write("/dynamic-workflow\r").unwrap();
    click_text(&mut pty, "stopped · 2/2");
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("two-looks") && screen.contains("check  1/1"),
        "the stopped run opens",
    );
    click_text(&mut pty, "r resume");
    let run = wait_for(&mut pty, "completed · 2/2 agents");
    assert!(run.contains("seen and checked"), "{run}");
    assert_eq!(server.request_count(), 5);

    pty.write("\r").unwrap();
    let details = wait_for(&mut pty, "Arguments");
    assert!(details.contains("{\"path\":\"src/a.rs\"}"), "{details}");
    pty.write("\x1b[F").unwrap();
    wait_for(&mut pty, "looked .. ' and ' .. checked");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "s save script");

    pty.write("s").unwrap();
    wait_for(&mut pty, "Save for every project as");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "What it does");
    pty.write("Looks at one file twice\r").unwrap();
    wait_for(&mut pty, "saved: ");
    let saved = fixture
        .roots()
        .global_dir()
        .join("dynamic_workflows/two-looks.lua");
    assert_eq!(
        std::fs::read_to_string(&saved).unwrap(),
        format!("-- Looks at one file twice\n{TWO_PHASES}")
    );
    std::fs::write(&saved, "return 'mine'").unwrap();
    pty.write("s").unwrap();
    wait_for(&mut pty, "Save for every project as");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "What it does");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "exists already");
    assert_eq!(std::fs::read_to_string(&saved).unwrap(), "return 'mine'");

    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("Save for every project as"),
        "escape closes only the name",
    );
    wait_for(&mut pty, "completed · 2/2 agents");
}
