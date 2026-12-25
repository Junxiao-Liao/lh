use std::time::{SystemTime, UNIX_EPOCH};

use lh_e2e::mock_llm::MockLlmServer;
use lh_e2e::pty::{line_containing, wait_for, wait_for_screen};
use serde_json::json;

use super::{fixture_with, open, text, tool_call, wait_for_end_of_turn};

const HOURS_AHEAD_OF_UTC: u64 = 5;

fn shown_minutes(row: &str) -> Option<u64> {
    let (hours, minutes) = row.split_whitespace().rev().find_map(|word| {
        let (hours, minutes) = word.split_once(':')?;
        Some((hours.parse::<u64>().ok()?, minutes.parse::<u64>().ok()?))
    })?;
    Some(hours * 60 + minutes)
}

#[test]
fn the_tree_shows_local_time_and_how_each_step_ended() {
    let server = MockLlmServer::start_texts(vec![
        tool_call(
            "job",
            "bash",
            json!({ "command": "echo building; sleep 1; exit 3", "disposition": "background" }),
        ),
        text("JOB_STARTED"),
        text("REPORT_READ"),
    ]);
    let fixture = fixture_with("tree-rows", &server);
    let timezone = [("TZ", "TST-5")];
    let mut pty = fixture.spawn_tui_with_args(&[], &timezone, 100, 30);
    wait_for(&mut pty, "Quick Start");
    pty.write("start the job\r").unwrap();
    wait_for_end_of_turn(&mut pty, "REPORT_READ");
    pty.write("/tree\r").unwrap();
    let tree = wait_for_screen(
        &mut pty,
        |screen| screen.contains("Conversation Tree") && screen.contains("REPORT_READ"),
        "the tree",
    );

    let row = |needle: &str| {
        line_containing(&tree, needle).unwrap_or_else(|| panic!("no {needle} in\n{tree}"))
    };
    let job = row("bash echo building");
    assert!(job.contains('↻') && !job.contains('✗'), "{tree}");
    let report = row("Background task failed (exit 3)");
    assert!(
        report.contains("task") && !report.contains("user"),
        "{tree}"
    );
    let last = row("REPORT_READ");
    assert!(last.contains("here"), "{tree}");
    let column = |line: &str| line.chars().position(|character| character == '▌');
    assert_eq!(column(last), column(row("start the job")), "{tree}");

    let utc_minutes = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        / 60;
    let local_minutes = utc_minutes + HOURS_AHEAD_OF_UTC * 60;
    let shown = shown_minutes(last).unwrap_or_else(|| panic!("{tree}"));
    let age = (local_minutes + 24 * 60 - shown) % (24 * 60);
    assert!(age <= 2, "shown {shown}, expected {local_minutes}: {tree}");
}

#[test]
fn the_tree_says_what_enter_does_in_a_narrow_window() {
    let server = MockLlmServer::start_texts(vec![text("ONLY_ANSWER")]);
    let fixture = fixture_with("tree-footer", &server);
    let mut pty = open(&fixture, 60, 20);
    pty.write("only question\r").unwrap();
    wait_for_end_of_turn(&mut pty, "ONLY_ANSWER");
    pty.write("/tree\r").unwrap();
    wait_for(&mut pty, "enter continue from here · esc close");
    pty.write("\x1b[H").unwrap();
    wait_for(&mut pty, "enter edit and send again · esc close");
    pty.write("\x1b[F").unwrap();
    wait_for(&mut pty, "enter continue from here · esc close");
}
