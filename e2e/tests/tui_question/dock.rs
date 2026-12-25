use std::path::PathBuf;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{wait_for, wait_for_screen};
use serde_json::json;

use super::{spawn_with_prompt, tool_messages};

#[test]
fn tui_ask_prompts_options_with_descriptions_and_returns_selected_label() {
    let fixture = TestFixture::new("question-options");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_opts_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                "questions": [{
                    "question": "Proceed with the next release step?",
                    "allow_freeform": true,
                    "options": [
                        { "label": "Proceed - resume closure", "description": "Verify release evidence and update docs." },
                        { "label": "Narrow scope - docs sync", "description": "Reconcile README and AGENTS only." },
                        { "label": "Choose another task", "description": "Pick a different milestone row." }
                    ]
                }]
            }),
        },
        MockTurnReply::Text {
            text: "Confirmed narrow scope.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configured_mock_server(&server.base_url());

    let mut pty = spawn_with_prompt(&fixture, "Pick a deployment plan", 100, 36);
    let screen = wait_for_screen(
        &mut pty,
        |text| {
            text.contains("Proceed with the next release step?")
                && text.contains("Verify release evidence and update docs.")
        },
        "question dock renders first option description",
    );
    assert!(screen.contains("waiting for you") && !screen.contains("esc stop"));
    assert!(screen.contains("Narrow scope - docs sync"));
    assert!(screen.contains("esc cancel"));
    assert_eq!(server.request_count(), 1);

    wait_for_screen(
        &mut pty,
        |text| {
            text.contains("Proceed with the next release step?") && text.contains("enter confirm")
        },
        "the question can be answered",
    );
    pty.write("\x1b[B\x1b[B\x1b[B").unwrap();
    let scrolled = wait_for(&mut pty, "Other (type custom answer)");
    assert!(scrolled.contains("Pick a different milestone row."));
    pty.write("\x1b[A\x1b[A\r").unwrap();

    let final_screen = wait_for(&mut pty, "Confirmed narrow scope.");
    assert!(!final_screen.contains("Your Answer"));

    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 2);
    let tools = tool_messages(&requests[1]);
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].0, "ask_opts_1");
    assert!(tools[0].1.contains("Narrow scope - docs sync"));
    assert!(!tools[0].1.contains("needs_input") && !tools[0].1.contains("rejected"));

    let sessions_dir = fixture.sessions_dir();
    let debug_logs: Vec<PathBuf> = std::fs::read_dir(&sessions_dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("debug.jsonl"))
        .filter(|path| path.is_file())
        .collect();
    assert!(
        !debug_logs.is_empty(),
        "missing debug log under {}",
        sessions_dir.display()
    );
    let debug_text = std::fs::read_to_string(&debug_logs[0]).unwrap();
    assert!(
        debug_text.contains("\"tool_name\":\"ask\"")
            && debug_text.contains("\"outcome\":\"completed\"")
    );
    assert!(!debug_text.contains("\"outcome\":\"rejected\""));
}

#[test]
fn tui_ask_supports_custom_other_answer_and_freeform_only_prompts() {
    let fixture = TestFixture::new("question-freeform");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_custom_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                "questions": [{
                    "question": "Which rollout strategy?",
                    "allow_freeform": true,
                    "options": [{ "label": "Canary" }, { "label": "Full rollout" }]
                }]
            }),
        },
        MockTurnReply::ToolCall {
            call_id: "ask_freeform_2".to_owned(),
            name: "ask".to_owned(),
            args: json!({ "questions": [{ "question": "Enter the target release tag" }] }),
        },
        MockTurnReply::Text {
            text: "All answers received.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configured_mock_server(&server.base_url());

    let mut pty = spawn_with_prompt(&fixture, "Start rollout", 100, 32);
    wait_for_screen(
        &mut pty,
        |text| {
            text.contains("Which rollout strategy?")
                && text.contains("Other (type custom answer)")
                && text.contains("enter confirm")
        },
        "question dock renders custom other option",
    );
    pty.write("\x1b[F\r").unwrap();
    let editing = wait_for(&mut pty, "Your Answer");
    assert!(editing.contains("type your answer..."));
    pty.write("\r").unwrap();
    let empty_warn = wait_for(&mut pty, "enter an answer before submitting");
    assert!(empty_warn.contains("Your Answer"));
    assert_eq!(server.request_count(), 1);

    pty.write("\x1b").unwrap();
    let back = wait_for_screen(
        &mut pty,
        |text| text.contains("Which rollout strategy?") && !text.contains("Your Answer"),
        "esc returns from custom input to option list",
    );
    assert!(back.contains("Canary"));

    pty.write("\x1b[F\r").unwrap();
    wait_for(&mut pty, "Your Answer");
    pty.write("custom staging rollout\r").unwrap();
    wait_for_screen(
        &mut pty,
        |text| text.contains("Enter the target release tag") && text.contains("enter submit"),
        "freeform-only question dock opens in input mode",
    );
    pty.write("v1.2.3\r").unwrap();
    wait_for(&mut pty, "All answers received.");

    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 3);
    let tools = tool_messages(&requests[2]);
    assert_eq!(tools.len(), 2);
    assert!(tools[0].1.contains("custom staging rollout"));
    assert!(tools[1].1.contains("v1.2.3"));
}
