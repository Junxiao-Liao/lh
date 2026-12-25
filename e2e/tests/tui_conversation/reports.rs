use lh_e2e::mock_llm::MockLlmServer;
use lh_e2e::pty::{wait_for, wait_for_screen};
use serde_json::json;

use super::{fixture_with, open, reopen, text, tool_call, wait_for_end_of_turn};

#[test]
fn a_command_of_several_lines_has_one_title_in_its_row_and_in_its_report() {
    let server = MockLlmServer::start_texts(vec![
        tool_call(
            "job",
            "bash",
            json!({
                "command": "echo first\nsleep 2\n\nexit 3",
                "disposition": "background"
            }),
        ),
        text("JOB_STARTED"),
        text("REPORT_READ"),
    ]);
    let fixture = fixture_with("report-command-lines", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("start the job\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("Tasks · 1 running") && screen.contains("echo first sleep 2 exit 3")
        },
        "the row of the command",
    );
    let live = wait_for_end_of_turn(&mut pty, "REPORT_READ");
    pty.kill();
    let mut pty = reopen(&fixture, 100, 30);
    let resumed = wait_for(&mut pty, "REPORT_READ");
    for screen in [live, resumed] {
        assert!(
            screen.contains("↻ Background task failed (exit 3): echo first sleep 2 exit 3"),
            "{screen}"
        );
        assert!(!screen.contains("Last output:"), "{screen}");
    }
}

#[test]
fn a_subagent_without_a_short_title_is_reported_by_its_task_and_shows_all_of_it_on_demand() {
    let server = MockLlmServer::start_texts(vec![
        tool_call(
            "delegate",
            "subagent",
            json!({
                "action": "spawn",
                "agent": "explore",
                "task": "Read every file of the project.\nThen write down LAST_WORDS",
                "background": true
            }),
        ),
        text("ONE_OF_TWO"),
        text("ONE_OF_TWO"),
        text("REPORT_READ"),
    ]);
    let fixture = fixture_with("report-subagent-lines", &server);
    let mut pty = open(&fixture, 60, 30);
    pty.write("delegate\r").unwrap();
    let brief = wait_for_end_of_turn(&mut pty, "REPORT_READ");
    assert!(
        brief.contains("▸ ↻ explore completed: Read every file"),
        "{brief}"
    );
    assert!(!brief.contains("(child c-"), "{brief}");
    pty.write("\x0f").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| {
            screen.contains("▾ ↻ explore completed: Read every file")
                && screen.contains("LAST_WORDS")
        },
        "the whole title",
    );
}
