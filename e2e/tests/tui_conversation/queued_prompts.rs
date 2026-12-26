use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, request_role_text};
use lh_e2e::pty::{line_containing, wait_for, wait_for_screen};
use serde_json::json;

use super::{fixture_with, open, reopen, text, tool_call, wait_for_end_of_turn};

fn position(screen: &str, needle: &str) -> usize {
    screen
        .find(needle)
        .unwrap_or_else(|| panic!("{needle} is missing in {screen}"))
}

#[test]
fn a_prompt_sent_during_work_waits_apart_until_the_model_reads_it() {
    let server = MockLlmServer::start_texts(vec![
        tool_call(
            "wait",
            "bash",
            json!({ "command": "echo started; sleep 3" }),
        ),
        text("BOTH_READ"),
    ]);
    let fixture = fixture_with("waiting-prompt", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("first question\r").unwrap();
    wait_for(&mut pty, "bash echo started");
    pty.write("second question\r").unwrap();
    let waiting = wait_for(&mut pty, "second question · queued");
    assert!(position(&waiting, "bash echo started") < position(&waiting, "second question"));

    let live = wait_for_end_of_turn(&mut pty, "BOTH_READ");
    assert!(!live.contains("queued"), "{live}");
    assert!(position(&live, "bash echo started") < position(&live, "▶ second question"));
    assert!(position(&live, "▶ second question") < position(&live, "BOTH_READ"));

    drop(pty);
    let mut pty = reopen(&fixture, 100, 30);
    let resumed = wait_for(&mut pty, "BOTH_READ");
    assert!(position(&resumed, "bash echo started") < position(&resumed, "▶ second question"));
}

#[test]
fn prompts_sent_while_the_session_opens_are_all_delivered() {
    let server = MockLlmServer::start_texts(vec![text("ANSWER_ONE"), text("ANSWER_TWO")]);
    let fixture = fixture_with("two-prompts", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("first question\r").unwrap();
    pty.write("second question\r").unwrap();
    let screen = wait_for_screen(
        &mut pty,
        |screen| screen.contains("ANSWER_") && !screen.contains("running"),
        "an answer",
    );
    for prompt in ["▶ first question", "▶ second question"] {
        assert_eq!(screen.matches(prompt).count(), 1, "{screen}");
    }
    let sent = server
        .recorded_json_requests()
        .iter()
        .map(|request| request_role_text(request, "user"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(sent.contains("first question"), "{sent}");
    assert!(sent.contains("second question"), "{sent}");
}

#[test]
fn prompts_that_cannot_be_sent_come_back_in_front_of_the_draft() {
    let server = MockLlmServer::start_texts(Vec::new());
    let fixture = fixture_with("returned-prompts", &server);
    let mut pty = open(&fixture, 100, 30);
    let _ = std::fs::remove_dir_all(fixture.sessions_dir());
    std::fs::write(fixture.sessions_dir(), "no place for sessions").unwrap();
    pty.write("first question\r").unwrap();
    pty.write("second question\r").unwrap();
    pty.write("a new draft").unwrap();
    let screen = wait_for_screen(
        &mut pty,
        |screen| {
            ["first question", "second question", "a new draft"]
                .iter()
                .all(|text| screen.contains(text))
                && !screen.contains("running")
        },
        "all texts in the input line",
    );
    assert!(
        position(&screen, "first question") < position(&screen, "second question")
            && position(&screen, "second question") < position(&screen, "a new draft"),
        "{screen}"
    );
    assert_eq!(server.request_count(), 0, "{screen}");
}

#[test]
fn the_report_of_a_background_command_is_short_and_the_same_after_a_resume() {
    let rows = (1..=9)
        .map(|row| format!("echo row_{row}; "))
        .collect::<String>();
    let command = format!("{rows}sleep 1; exit 3");
    let server = MockLlmServer::start_texts(vec![
        tool_call(
            "job",
            "bash",
            json!({ "command": command, "disposition": "background" }),
        ),
        text("STARTED"),
        text("REPORT_READ"),
    ]);
    let fixture = fixture_with("background-report", &server);
    let mut pty = open(&fixture, 100, 30);
    pty.write("start the job\r").unwrap();
    let live = wait_for_end_of_turn(&mut pty, "REPORT_READ");
    let title = line_containing(&live, "Background task failed (exit 3)")
        .unwrap_or_else(|| panic!("{live}"))
        .to_owned();
    assert!(title.contains(" lines"), "{live}");
    assert!(
        live.contains("╎ row_9") && !live.contains("╎ row_2"),
        "{live}"
    );
    assert!(!live.contains("sent to model"), "{live}");

    drop(pty);
    let mut pty = reopen(&fixture, 100, 30);
    let resumed = wait_for(&mut pty, "REPORT_READ");
    assert_eq!(
        line_containing(&resumed, "Background task failed").map(str::trim_end),
        Some(title.trim_end()),
        "{resumed}"
    );
}

#[test]
fn every_task_given_to_a_subagent_during_a_turn_runs_also_after_an_interrupt() {
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::GatedPartialText {
            prefix: "FIRST_PART".to_owned(),
        },
        text("REPORT_ONE"),
        text("REPORT_TWO"),
    ]);
    let fixture = fixture_with("waiting-subtasks", &server);
    let mut pty = open(&fixture, 100, 36);
    pty.write("question\r").unwrap();
    wait_for(&mut pty, "FIRST_PART");
    for task in ["count the files", "read the notes"] {
        pty.write(&format!("/subtask explore {task}\r")).unwrap();
        wait_for(&mut pty, "starts when this turn ends");
    }
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("REPORT_ONE") && screen.contains("REPORT_TWO"),
        "the reports of both tasks",
    );
    let asked = server
        .recorded_json_requests()
        .iter()
        .map(|request| request_role_text(request, "user"))
        .collect::<Vec<_>>();
    for task in ["count the files", "read the notes"] {
        let requests = asked.iter().filter(|text| text.contains(task)).count();
        assert_eq!(requests, 1, "{asked:?}");
    }
    server.release_holds();
}
