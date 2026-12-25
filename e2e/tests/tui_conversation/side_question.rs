use std::time::Duration;

use lh_e2e::{
    fixtures::TestFixture,
    mock_llm::{MockLlmServer, MockTurnReply, request_tool_names},
    pty::{status_line, wait_for, wait_for_screen},
};
use serde_json::json;

fn text(text: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    }
}

#[test]
fn a_side_question_is_answered_while_a_command_runs() {
    let fixture = TestFixture::new("side-question-running");
    let wait = if cfg!(windows) {
        "Start-Sleep 4"
    } else {
        "sleep 4"
    };
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "slow".to_owned(),
            name: "bash".to_owned(),
            args: json!({ "command": wait }),
        },
        text("SIDE_REPLY"),
        text("MAIN_REPLY"),
    ]);
    fixture.configured_mock_server(&server.base_url());
    fixture.configure_key("approval.mode", "yolo");
    let mut pty = fixture.spawn_tui(120, 40);
    wait_for(&mut pty, "Quick Start");
    pty.write("run it\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains(wait) && status_line(screen).contains("running"),
        "the running command",
    );
    pty.read_for(Duration::from_millis(300));
    pty.write("/btw what is {{question}} doing\r").unwrap();
    wait_for(&mut pty, "SIDE_REPLY");
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "MAIN_REPLY");

    let requests = server.captured_json_requests();
    assert_eq!(
        request_tool_names(&requests[0]),
        request_tool_names(&requests[1]),
        "the tools are part of the text that the provider can reuse"
    );
    assert_eq!(requests[1]["tool_choice"], "none");
    assert!(
        requests[1]["messages"]
            .as_array()
            .unwrap()
            .starts_with(requests[0]["messages"].as_array().unwrap())
    );
    assert!(
        requests[1]["messages"]
            .to_string()
            .contains("what is {{question}} doing"),
        "text in braces stays as the person typed it"
    );
}

#[test]
fn a_side_answer_without_text_says_so() {
    let fixture = TestFixture::new("side-question-empty");
    let server = MockLlmServer::start_texts(vec![text("MAIN_REPLY"), text("")]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(80, 24);
    wait_for(&mut pty, "Quick Start");
    pty.write("begin\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("MAIN_REPLY") && !status_line(screen).contains("running"),
        "the first answer",
    );
    pty.write("/btw and now\r").unwrap();
    wait_for(&mut pty, "the model answered without text");
}
