use std::time::Duration;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use lh_e2e::pty::{
    line_containing, mouse_click, status_line, text_position, wait_for, wait_for_screen,
};
use serde_json::json;

use super::{final_text, spawn_asking, tool_call, tool_messages};

const QUESTION: &str = "Run this command?";

fn create_file(call_id: &str, name: &str) -> MockTurnReply {
    tool_call(
        call_id,
        "bash",
        json!({ "command": lh_e2e::shell_create_file_command(name) }),
    )
}

#[test]
fn typing_never_answers_an_approval() {
    let fixture = TestFixture::new("approval-typing");
    let server = MockLlmServer::start(
        vec![create_file("make", "made.txt"), final_text("Made it.")],
        "REVIEW\nthis changes files",
    );
    let mut pty = spawn_asking(&fixture, &server, "manual", (100, 30));
    wait_for(&mut pty, "/model");
    pty.write("make a file\r").unwrap();
    pty.write("note 1 y").unwrap();

    let opened = wait_for_screen(
        &mut pty,
        |text| text.contains(QUESTION) && text.contains("note 1 y"),
        "the approval opens above the draft",
    );
    assert!(opened.contains("esc answer this"), "{opened}");
    assert!(!opened.contains("enter confirm"), "{opened}");
    let bar = status_line(&opened);
    assert!(
        bar.contains("waiting for you") && !bar.contains("esc stop"),
        "{bar}"
    );

    pty.write(" 2 n\r").unwrap();
    let armed = wait_for_screen(
        &mut pty,
        |text| text.contains(QUESTION) && text.contains("enter confirm"),
        "the sent draft gives the keys to the approval",
    );
    assert!(armed.contains("· queued"), "{armed}");
    assert!(!fixture.root.join("made.txt").exists());

    pty.write("2").unwrap();
    pty.read_for(Duration::from_millis(1200));
    let moved = pty.screen_text();
    assert!(moved.contains(QUESTION), "{moved}");
    pty.write("1\r").unwrap();
    let finished = wait_for(&mut pty, "Made it.");
    assert!(fixture.root.join("made.txt").exists());
    assert!(!finished.contains(QUESTION));

    pty.write("\x0f").unwrap();
    let full = wait_for_screen(
        &mut pty,
        |screen| !screen.contains("brief ctrl+o"),
        "full output",
    );
    let row = line_containing(&full, "✓ bash").unwrap();
    assert!(
        row.contains("ms"),
        "the wait is not part of the tool time: {row}"
    );
    let requests = server.recorded_json_requests();
    assert!(
        requests
            .last()
            .unwrap()
            .to_string()
            .contains("note 1 y 2 n")
    );
}

#[test]
fn an_approval_waits_visibly_below_a_full_screen_page() {
    let fixture = TestFixture::new("approval-covered");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "First answer.".to_owned(),
                delay_ms: 1500,
            },
            create_file("make", "made.txt"),
            final_text("Understood."),
        ],
        "REVIEW\nthis changes files",
    );
    let mut pty = spawn_asking(&fixture, &server, "manual", (100, 30));
    wait_for(&mut pty, "/model");
    pty.write("wait a moment\r").unwrap();
    server.wait_for_requests(1, Duration::from_secs(8));
    pty.write("make a file\r").unwrap();
    wait_for(&mut pty, "· queued");
    pty.write("/config\r").unwrap();
    wait_for(&mut pty, "Approvals");

    let covered = wait_for(&mut pty, "waiting for you: Run this command?");
    assert!(!covered.contains("enter confirm"), "{covered}");
    pty.write("1").unwrap();
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |text| text.contains(QUESTION) && text.contains("enter confirm"),
        "the approval is shown after the page is closed",
    );
    assert!(!fixture.root.join("made.txt").exists());

    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Understood.");
    assert!(!fixture.root.join("made.txt").exists());
    assert!(tool_output(&server, "make").contains("the user rejected the action"));
}

#[test]
fn a_click_on_a_choice_answers_it() {
    let fixture = TestFixture::new("approval-click");
    let server = MockLlmServer::start(
        vec![create_file("make", "made.txt"), final_text("Understood.")],
        "REVIEW\nthis changes files",
    );
    let mut pty = spawn_asking(&fixture, &server, "manual", (60, 20));
    wait_for(&mut pty, "/model");
    pty.write("make a file\r").unwrap();
    let armed = wait_for(&mut pty, "enter confirm");
    let (column, row) = text_position(&armed, "2 deny").unwrap();
    let blank = line_containing(&armed, "2 deny")
        .unwrap()
        .trim_end()
        .chars()
        .count()
        + 2;
    mouse_click(&mut pty, blank, row);
    pty.read_for(Duration::from_millis(500));
    let unanswered = pty.screen_text();
    assert!(unanswered.contains("enter confirm"), "{unanswered}");
    mouse_click(&mut pty, column, row);
    wait_for(&mut pty, "Understood.");
    assert!(!fixture.root.join("made.txt").exists());
}

#[test]
fn enter_in_the_task_list_opens_the_task_and_not_the_approval() {
    let fixture = TestFixture::new("approval-task-list");
    let server = MockLlmServer::start(
        vec![
            tool_call(
                "sleeper",
                "bash",
                json!({
                    "command": "sleep 60",
                    "disposition": "background",
                    "description": "sleeper",
                }),
            ),
            create_file("make", "made.txt"),
            final_text("Understood."),
        ],
        "REVIEW\nthis changes files",
    );
    let mut pty = spawn_asking(&fixture, &server, "manual", (100, 30));
    wait_for(&mut pty, "/model");
    pty.write("make a file\r").unwrap();
    wait_for(&mut pty, "enter confirm");
    pty.write("\r").unwrap();
    let listed = wait_for_screen(
        &mut pty,
        |text| text.contains("made.txt") && text.contains("enter confirm"),
        "the second approval opens above the task list",
    );
    let (column, row) = text_position(&listed, "↓ tasks").unwrap();
    mouse_click(&mut pty, column + 1, row);
    let in_list = wait_for(&mut pty, "enter output");
    assert!(in_list.contains("esc answer this"), "{in_list}");
    assert!(!in_list.contains("enter confirm"), "{in_list}");

    pty.read_for(Duration::from_millis(1200));
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |text| !text.contains("enter output"),
        "enter opens the output of the task",
    );
    assert!(!fixture.root.join("made.txt").exists());
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "esc answer this");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "enter confirm");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Understood.");
    assert!(fixture.root.join("made.txt").exists());
}

#[test]
fn typing_when_a_text_question_opens_does_not_answer_it() {
    let fixture = TestFixture::new("question-typing");
    let server = MockLlmServer::start(
        vec![
            tool_call(
                "name",
                "ask",
                json!({ "questions": [{ "question": "Which name?" }] }),
            ),
            final_text("Named."),
        ],
        "ALLOW",
    );
    let mut pty = spawn_asking(&fixture, &server, "manual", (100, 30));
    wait_for(&mut pty, "/model");
    pty.write("name it\r").unwrap();
    pty.write("also the docs").unwrap();
    let typed = wait_for_screen(
        &mut pty,
        |text| text.contains("esc answer this") && text.contains("also the docs"),
        "the question opens above the draft",
    );
    assert!(!typed.contains("enter submit"), "{typed}");
    assert!(
        line_containing(&typed, "also the docs")
            .unwrap()
            .starts_with('▶'),
        "{typed}"
    );
    assert!(typed.contains("esc answer this"), "{typed}");
    assert!(!typed.contains('┏'), "{typed}");
    pty.write("\r").unwrap();
    let ready = wait_for_screen(
        &mut pty,
        |text| text.contains("· queued") && text.contains("enter submit"),
        "the question can be answered once the typing stopped",
    );
    assert!(ready.contains('┏'), "{ready}");
    pty.write("sky\r").unwrap();
    wait_for(&mut pty, "Named.");
    let answers = tool_messages(&server.recorded_json_requests()[1]);
    assert!(answers[0].1.ends_with("sky"), "{answers:?}");
}
