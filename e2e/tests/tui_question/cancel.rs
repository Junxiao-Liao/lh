use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{mouse_click, text_position, wait_for, wait_for_screen};
use serde_json::json;

use super::{spawn_with_prompt, tool_messages};

#[test]
fn tui_ask_supports_mouse_click_digit_choice_and_esc_cancel() {
    let fixture = TestFixture::new("question-interactions");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_click_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                "questions": [{
                    "question": "Pick option by click",
                    "options": [{ "label": "Alpha choice" }, { "label": "Beta choice" }],
                    "allow_freeform": false
                }]
            }),
        },
        MockTurnReply::ToolCall {
            call_id: "ask_digit_2".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                "questions": [{
                    "question": "Pick option by digit",
                    "options": [{ "label": "First item" }, { "label": "Second item" }],
                    "allow_freeform": false
                }]
            }),
        },
        MockTurnReply::ToolCall {
            call_id: "ask_cancel_3".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                "questions": [{
                    "question": "Cancel this question",
                    "options": [{ "label": "Continue" }, { "label": "Stop" }],
                    "allow_freeform": false
                }]
            }),
        },
        MockTurnReply::Text {
            text: "Flow complete.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configured_mock_server(&server.base_url());

    let mut pty = spawn_with_prompt(&fixture, "Run interaction sequence", 100, 32);
    let first = wait_for_screen(
        &mut pty,
        |text| text.contains("Beta choice") && text.contains("enter confirm"),
        "first question can be answered",
    );
    assert!(!first.contains("Other (type custom answer)"));
    let (click_x, click_y) = text_position(&first, "Beta choice").expect("Beta choice coordinates");
    mouse_click(&mut pty, click_x, click_y);

    wait_for_screen(
        &mut pty,
        |text| text.contains("Second item") && text.contains("enter confirm"),
        "second question can be answered",
    );
    pty.write("2").unwrap();
    wait_for(&mut pty, "▶ [2] Second item");
    assert_eq!(server.request_count(), 2);
    pty.write("\r").unwrap();

    wait_for_screen(
        &mut pty,
        |text| text.contains("Cancel this question") && text.contains("Continue"),
        "third question dock renders options",
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "Flow complete.");

    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 4);
    let tools = tool_messages(&requests[3]);
    assert_eq!(tools.len(), 3);
    assert!(tools[0].1.contains("Beta choice"));
    assert!(tools[1].1.contains("Second item"));
    assert!(tools[2].1.contains("the question was cancelled"));
    assert!(!tools[2].1.contains("needs_input"));
}

#[test]
fn tui_ask_supports_bracketed_paste_and_ctrl_c_cancel() {
    let fixture = TestFixture::new("question-paste-interrupt");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_paste_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                "questions": [{
                    "question": "Provide deployment notes or pick a preset.",
                    "allow_freeform": true,
                    "options": [{ "label": "Use default notes" }, { "label": "Skip notes" }]
                }]
            }),
        },
        MockTurnReply::ToolCall {
            call_id: "ask_interrupt_2".to_owned(),
            name: "ask".to_owned(),
            args: json!({ "questions": [{ "question": "Interrupt this prompt with Ctrl+C?" }] }),
        },
        MockTurnReply::Text {
            text: "Paste and interrupt handled.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configured_mock_server(&server.base_url());

    let mut pty = spawn_with_prompt(&fixture, "Run paste and interrupt", 100, 32);
    wait_for_screen(
        &mut pty,
        |text| {
            text.contains("Provide deployment notes or pick a preset.")
                && text.contains("Use default notes")
                && text.contains("enter confirm")
        },
        "paste question dock renders options",
    );
    pty.write("\x1b[200~ship after\x1b[201~").unwrap();
    wait_for(&mut pty, "ship after");
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |text| text.contains("Use default notes") && !text.contains("Your Answer"),
        "esc closes the text field",
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "esc again discards your answers");
    pty.write("\x1b[200~ green ci\x1b[201~").unwrap();
    wait_for_screen(
        &mut pty,
        |text| text.contains("ship after green ci") && !text.contains("esc again discards"),
        "a paste keeps the answers",
    );
    pty.write("\r").unwrap();

    wait_for_screen(
        &mut pty,
        |text| {
            text.contains("Interrupt this prompt with Ctrl+C?")
                && text.contains("type your answer...")
        },
        "ctrl+c question dock opens in input mode",
    );
    pty.write("\x03").unwrap();
    wait_for(&mut pty, "Paste and interrupt handled.");

    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 3);
    let tools = tool_messages(&requests[2]);
    assert_eq!(tools.len(), 2);
    assert!(tools[0].1.contains("ship after green ci"));
    assert!(tools[1].1.contains("the question was cancelled"));
}
