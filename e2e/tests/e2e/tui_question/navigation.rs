use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{mouse_click, text_position, wait_for, wait_for_screen};
use serde_json::json;

use super::{spawn_with_prompt, tool_messages};

#[test]
fn tui_ask_single_select_supports_note_via_n_key() {
    let fixture = TestFixture::new("question-single-note");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_note_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                "questions": [{
                    "question": "How should we proceed with the refactor?",
                    "options": [{ "label": "Keep current" }, { "label": "Refactor module" }],
                    "allow_freeform": false
                }]
            }),
        },
        MockTurnReply::Text {
            text: "Noted and refactoring.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configured_mock_server(&server.base_url());

    let mut pty = spawn_with_prompt(&fixture, "Review refactor plan", 100, 32);
    wait_for_screen(
        &mut pty,
        |text| text.contains("How should we proceed with the refactor?") && text.contains("n note"),
        "single-select question dock renders action bar",
    );
    pty.write("n").unwrap();
    let note_open = wait_for(&mut pty, "Note ━");
    assert!(note_open.contains("enter done"));
    pty.write("keep public API stable\r").unwrap();
    let with_note = wait_for(&mut pty, "Note: keep public API stable");
    assert!(with_note.contains("n edit note"));
    wait_for_screen(
        &mut pty,
        |text| text.contains("Refactor module") && text.contains("enter confirm"),
        "the question can be answered",
    );
    pty.write("\x1b[B\r").unwrap();
    wait_for(&mut pty, "Noted and refactoring.");

    let requests = server.recorded_json_requests();
    let tools = tool_messages(&requests[1]);
    assert!(
        tools[0]
            .1
            .contains("Refactor module\nNote: keep public API stable")
    );
}

#[test]
fn tui_ask_multi_select_supports_toggles_custom_other_notes_and_validation() {
    let fixture = TestFixture::new("question-multi-select");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_invalid_multi".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                "questions": [{ "question": "Invalid empty multi?", "allow_multiple": true }]
            }),
        },
        MockTurnReply::ToolCall {
            call_id: "ask_multi_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                "questions": [{
                    "question": "Which checks should run?",
                    "options": [{ "label": "Lint" }, { "label": "Unit checks" }, { "label": "Docs sync" }],
                    "allow_multiple": true,
                    "allow_freeform": true
                }]
            }),
        },
        MockTurnReply::Text {
            text: "Checks scheduled.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configured_mock_server(&server.base_url());

    let mut pty = spawn_with_prompt(&fixture, "Configure release checks", 100, 32);
    wait_for_screen(
        &mut pty,
        |text| text.contains("0 selected") && text.contains("enter toggle"),
        "multi-select question can be answered",
    );
    pty.write("\r").unwrap();
    assert!(wait_for(&mut pty, "1 selected").contains("[x] [1] Lint"));
    pty.write("\r").unwrap();
    assert!(wait_for(&mut pty, "0 selected").contains("[ ] [1] Lint"));
    pty.write("\x1b[B\x1b[B\x1b[B\x1b[B").unwrap();
    wait_for(&mut pty, "▶ [ Next → ]");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "select at least one with space");

    pty.write("\x1b[B ").unwrap();
    let one_selected = wait_for(&mut pty, "1 selected");
    let (click_x, click_y) =
        text_position(&one_selected, "Docs sync").expect("Docs sync coordinates");
    mouse_click(&mut pty, click_x, click_y);
    assert!(wait_for(&mut pty, "2 selected").contains("[x] [3] Docs sync"));

    pty.write("\x1b[B\r").unwrap();
    wait_for(&mut pty, "Your answer");
    pty.write("Release notes\r").unwrap();
    assert!(wait_for(&mut pty, "Other: Release notes").contains("3 selected"));

    pty.write("n").unwrap();
    wait_for(&mut pty, "Note ━");
    pty.write("run in CI only\r").unwrap();
    assert!(wait_for(&mut pty, "Note: run in CI only").contains("n edit note"));

    pty.write("\x1b[B").unwrap();
    wait_for(&mut pty, "▶ [ Next → ]");
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |text| text.contains("▶ [1] Submit"),
        "review can be answered",
    );
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Checks scheduled.");

    let requests = server.recorded_json_requests();
    let tools = tool_messages(&requests[2]);
    assert!(
        tools[0]
            .1
            .contains("options must not be empty when allow_multiple is true")
    );
    assert!(
        tools[1]
            .1
            .contains("- Lint\n- Docs sync\n- Release notes\nNote: run in CI only")
    );
}

fn verify_batch_tab_switching_and_checkmark(pty: &mut lh_e2e::pty::Pty) {
    pty.write("\t").unwrap();
    wait_for(pty, "Which checks to enable?");
    pty.write("\x1b[Z").unwrap();
    wait_for(pty, "Which auth method?");
    pty.write("\x1b[C").unwrap();
    wait_for(pty, "Which checks to enable?");
    pty.write("\x1b[D").unwrap();
    wait_for(pty, "Which auth method?");
    pty.write("n").unwrap();
    wait_for(pty, "Note ━");
    pty.write("\tprefer PKCE").unwrap();
    wait_for_screen(
        pty,
        |text| text.contains("Note ━") && text.contains("prefer PKCE"),
        "Tab keeps note editor active",
    );
    pty.write("\r").unwrap();
    wait_for(pty, "Note: prefer PKCE");
    pty.write("\r").unwrap();
    assert!(wait_for(pty, "Which checks to enable?").contains("✓ Auth"));
    pty.write("\x1b[D").unwrap();
    wait_for_screen(
        pty,
        |text| text.contains("Which auth method?") && text.contains("✓ [1] OAuth 2.0"),
        "going left back to Q1 shows persistent checkmark",
    );
    pty.write("\x1b[B").unwrap();
    let q1_unfocused = wait_for_screen(
        pty,
        |text| text.contains("▶   [2] API keys") && text.contains("✓ [1] OAuth 2.0"),
        "chosen single-select option keeps checkmark when unfocused",
    );
    assert!(!q1_unfocused.contains('○'), "{q1_unfocused}");
    pty.write("\x1b[C").unwrap();
    wait_for(pty, "Which checks to enable?");
}

#[test]
fn tui_ask_multi_question_batch_tabs_notes_and_review_submit() {
    let fixture = TestFixture::new("question-multi-batch");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_batch_1".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                "questions": [
                    {
                        "header": "Auth",
                        "question": "Which auth method?",
                        "options": [{ "label": "OAuth 2.0 (Recommended)" }, { "label": "API keys" }],
                        "allow_freeform": false
                    },
                    {
                        "header": "Checks",
                        "question": "Which checks to enable?",
                        "options": [{ "label": "Lint" }, { "label": "Tests" }],
                        "allow_multiple": true,
                        "allow_freeform": false
                    }
                ]
            }),
        },
        MockTurnReply::Text {
            text: "Batch configuration saved.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configured_mock_server(&server.base_url());

    let mut pty = spawn_with_prompt(&fixture, "Configure auth and checks", 100, 32);
    let q1 = wait_for_screen(
        &mut pty,
        |text| {
            text.contains("Which auth method?")
                && text.contains("□ Auth")
                && text.contains("□ Checks")
                && text.contains("enter confirm")
        },
        "multi-question dock renders tab bar",
    );
    assert!(q1.contains("□ Auth   □ Checks   Submit"), "{q1}");
    assert!(q1.contains("←→ questions"), "{q1}");
    verify_batch_tab_switching_and_checkmark(&mut pty);
    pty.write("\r").unwrap();
    wait_for(&mut pty, "1 selected");
    pty.write("\x1b[B ").unwrap();
    wait_for(&mut pty, "2 selected");
    pty.write("\x1b[B").unwrap();
    wait_for(&mut pty, "▶ [ Next → ]");
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |text| text.contains("▶ [1] Submit"),
        "multi-question review can be answered",
    );
    pty.write("\x1b[C").unwrap();
    wait_for(&mut pty, "▶ [2] Cancel");
    pty.write("\x1b[D").unwrap();
    wait_for(&mut pty, "▶ [1] Submit");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Batch configuration saved.");

    let requests = server.recorded_json_requests();
    let tools = tool_messages(&requests[1]);
    assert!(
        tools[0]
            .1
            .contains("Q: Which auth method?\nA: OAuth 2.0 (Recommended)\nNote: prefer PKCE")
    );
    assert!(
        tools[0]
            .1
            .contains("Q: Which checks to enable?\nA:\n- Lint\n- Tests")
    );
}

#[test]
fn tui_ask_text_question_can_be_left_with_tab_and_keeps_the_text() {
    let fixture = TestFixture::new("question-text-tab");
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_mixed".to_owned(),
            name: "ask".to_owned(),
            args: json!({
                "questions": [
                    {
                        "header": "Color",
                        "question": "Which color?",
                        "options": [{ "label": "Red" }, { "label": "Blue" }],
                        "allow_freeform": false
                    },
                    { "header": "Name", "question": "Which name?" }
                ]
            }),
        },
        MockTurnReply::Text {
            text: "Named.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = spawn_with_prompt(&fixture, "Name it", 100, 32);
    wait_for(&mut pty, "enter confirm");
    pty.write("\r").unwrap();
    let name = wait_for(&mut pty, "Which name?");
    assert!(name.contains("enter next · tab questions"), "{name}");
    pty.write("sky").unwrap();
    wait_for(&mut pty, "sky");
    pty.write("\x1b[Z").unwrap();
    wait_for(&mut pty, "enter confirm");
    pty.write("\x1b[B\r").unwrap();
    wait_for_screen(
        &mut pty,
        |text| text.contains("Which name?") && text.contains("sky"),
        "the text is still there",
    );

    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "esc again discards your answers");
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |text| text.contains("▶ [1] Submit"),
        "enter goes on after a single esc",
    );
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Named.");
    let requests = server.recorded_json_requests();
    let tools = tool_messages(&requests[1]);
    assert!(tools[0].1.contains("Q: Which color?\nA: Blue"));
    assert!(tools[0].1.contains("Q: Which name?\nA: sky"));
}

#[test]
fn many_questions_at_once_can_all_be_reached_and_answered() {
    let fixture = TestFixture::new("question-many");
    let topics = [
        "Language",
        "Database",
        "Framework",
        "Hosting",
        "License",
        "Name",
    ];
    let questions = topics
        .iter()
        .map(|topic| {
            json!({
                "header": topic,
                "question": format!("Which {topic}?"),
                "options": [{ "label": format!("{topic} A") }, { "label": format!("{topic} B") }],
                "allow_freeform": false
            })
        })
        .collect::<Vec<_>>();
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "ask_many".to_owned(),
            name: "ask".to_owned(),
            args: json!({ "questions": questions }),
        },
        MockTurnReply::Text {
            text: "Everything is clear.".to_owned(),
            delay_ms: 0,
        },
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = spawn_with_prompt(&fixture, "Set it up", 60, 20);
    for topic in topics {
        let screen = wait_for(&mut pty, &format!("Which {topic}?"));
        assert!(screen.contains(&format!("□ {topic}")), "{screen}");
        wait_for(&mut pty, "enter confirm");
        pty.write("\r").unwrap();
    }
    wait_for(&mut pty, "▶ [1] Submit");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "Everything is clear.");
    let requests = server.recorded_json_requests();
    let answers = &tool_messages(&requests[1])[0].1;
    for topic in topics {
        assert!(
            answers.contains(&format!("Q: Which {topic}?\nA: {topic} A")),
            "{answers}"
        );
    }
}
