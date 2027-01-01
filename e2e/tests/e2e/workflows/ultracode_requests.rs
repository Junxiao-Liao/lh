use std::{fs, time::Duration};

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{
    MockLlmServer, MockTurnReply, request_role_text, request_system_text, request_tool_names,
};
use lh_e2e::pty::{status_line, wait_for, wait_for_screen};
use serde_json::{Value, json};

use super::{opened_session::text, run_screen::tui_fixture};

pub(super) const INSTRUCTION: &str = "[ultracode: on for this turn only]";

fn messages(request: &Value) -> &[Value] {
    request["messages"]
        .as_array()
        .unwrap_or_else(|| panic!("no messages in {request}"))
}

fn last_user_message(request: &Value) -> String {
    messages(request)
        .iter()
        .rfind(|message| message["role"] == "user")
        .and_then(|message| message["content"].as_str())
        .unwrap_or_else(|| panic!("no user message in {request}"))
        .to_owned()
}

pub(super) fn latest_user_message(server: &MockLlmServer) -> String {
    let requests = server.captured_json_requests();
    last_user_message(requests.last().expect("a request"))
}

fn read_notes(call_id: &str, prompt_tokens: u64) -> MockTurnReply {
    let frame = json!({
        "choices": [{
            "delta": { "tool_calls": [{
                "index": 0,
                "id": call_id,
                "function": { "name": "read", "arguments": "{\"path\":\"notes.txt\"}" }
            }] },
            "finish_reason": "tool_calls"
        }],
        "usage": { "prompt_tokens": prompt_tokens, "completion_tokens": 10 }
    });
    MockTurnReply::Raw {
        content_type: "text/event-stream",
        payload: format!("data: {frame}\n\ndata: [DONE]\n\n"),
    }
}

#[test]
fn ultracode_adds_its_instruction_to_one_message_and_leaves_the_rest_of_the_requests_alone() {
    let server = MockLlmServer::start_texts(vec![
        text("first answer"),
        text("second answer"),
        text("third answer"),
        text("fourth answer"),
    ]);
    let fixture = tui_fixture("ultracode-request", &server, "manual");
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    for (prompt, answer) in [
        ("say hello", "first answer"),
        ("ultracode the parser", "second answer"),
        ("thanks", "third answer"),
    ] {
        pty.write(&format!("{prompt}\r")).unwrap();
        wait_for_screen(
            &mut pty,
            |screen| screen.contains(answer) && !status_line(screen).contains("running"),
            answer,
        );
    }
    let screen = pty.screen_text();
    assert!(screen.contains("▶ ultracode the parser"), "{screen}");
    assert!(!screen.contains("dynamic_workflow"), "{screen}");
    drop(pty);

    let mut pty = fixture.spawn_tui_with_args(&["resume", "--last"], &[], 100, 30);
    let reopened = wait_for(&mut pty, "third answer");
    assert!(reopened.contains("▶ ultracode the parser"), "{reopened}");
    assert!(!reopened.contains("dynamic_workflow"), "{reopened}");
    pty.write("/tree\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("lh › tree") && screen.contains("ultracode the parser"),
        "the message in the tree",
    );
    pty.write("\x1b").unwrap();
    wait_for(&mut pty, "manual · m1");
    pty.write("and now\r").unwrap();
    wait_for(&mut pty, "fourth answer");

    let requests = server.captured_json_requests();
    assert_eq!(requests.len(), 4);
    assert_eq!(last_user_message(&requests[0]), "say hello");
    let marked = last_user_message(&requests[1]);
    assert!(
        marked.starts_with(&format!("the parser\n\n{INSTRUCTION}\n"))
            && marked.contains("dynamic_workflow"),
        "{marked}"
    );
    assert_eq!(last_user_message(&requests[2]), "thanks");
    assert_eq!(last_user_message(&requests[3]), "and now");
    for pair in requests.windows(2) {
        assert_eq!(
            pair[0]["tools"].to_string(),
            pair[1]["tools"].to_string(),
            "the tools changed"
        );
        assert_eq!(
            request_system_text(&pair[0]),
            request_system_text(&pair[1]),
            "the system text changed"
        );
        assert!(
            messages(&pair[1]).starts_with(messages(&pair[0])),
            "what was already sent changed\nearlier: {:#}\nlater: {:#}",
            pair[0]["messages"],
            pair[1]["messages"]
        );
    }
    let last = requests[3]["messages"].to_string();
    assert_eq!(last.matches(INSTRUCTION).count(), 1, "{last}");
}

#[test]
fn ultracode_outlives_a_summary_within_its_turn() {
    let server = MockLlmServer::start_texts(vec![
        read_notes("first-read", 2_000),
        read_notes("second-read", 14_000),
        text("SHORT_SUMMARY"),
        text("WORK_DONE"),
    ]);
    let fixture = tui_fixture("ultracode-summary", &server, "manual");
    fs::write(
        fixture.root.join("notes.txt"),
        "a longer line of notes\n".repeat(1_900),
    )
    .unwrap();
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    pty.write("ultracode the notes\r").unwrap();
    wait_for(&mut pty, "WORK_DONE");
    let requests = server.captured_json_requests();
    assert_eq!(requests.len(), 4);
    let summarized = requests[2].to_string();
    assert!(!summarized.contains(INSTRUCTION), "{summarized}");
    let continued = request_role_text(&requests[3], "user");
    assert!(
        continued.contains("SHORT_SUMMARY") && continued.contains(INSTRUCTION),
        "{continued}"
    );
}

async fn ultracode_through_acp(native_delegation: bool) {
    let fixture = TestFixture::new(&format!("ultracode-acp-{native_delegation}"));
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::Text {
            text: "first".to_owned(),
            delay_ms: 1_200,
        },
        text("steered"),
        text("done"),
    ]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let opened = client
        .call(
            "session/new",
            json!({
                "cwd": fixture.root,
                "mcpServers": [],
                "_meta": { "acpc/nativeDelegation": native_delegation }
            }),
            |_, _| json!({}),
        )
        .await;
    let session = opened["result"]["sessionId"].as_str().expect("session id");
    let prompt =
        |text: &str| json!({ "sessionId": session, "prompt": [{ "type": "text", "text": text }] });
    let running = client
        .send_request("session/prompt", prompt("ultracode the parser"))
        .await;
    server
        .wait_for_requests_async(1, Duration::from_secs(10))
        .await;
    client
        .call(
            "session/steer",
            prompt("ultracode the lexer too"),
            |_, _| json!({}),
        )
        .await;
    client.wait_for_id(running, &mut |_, _| json!({})).await;
    client
        .call("session/prompt", prompt("thanks"), |_, _| json!({}))
        .await;

    let requests = server.captured_json_requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(
        request_tool_names(&requests[0]).contains(&"dynamic_workflow".to_owned()),
        native_delegation
    );
    for (request, typed, stripped) in [
        (&requests[0], "ultracode the parser", "the parser"),
        (&requests[1], "ultracode the lexer too", "the lexer too"),
    ] {
        let sent = last_user_message(request);
        if native_delegation {
            assert!(
                sent.starts_with(&format!("{stripped}\n\n{INSTRUCTION}\n")),
                "{sent}"
            );
        } else {
            assert_eq!(sent, typed, "{sent}");
        }
        assert_eq!(sent.contains(INSTRUCTION), native_delegation, "{sent}");
    }
    assert_eq!(last_user_message(&requests[2]), "thanks");
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn ultracode_works_in_a_client_that_leaves_delegation_on() {
    ultracode_through_acp(true).await;
}

#[tokio::test]
async fn ultracode_is_an_ordinary_word_in_a_client_that_switches_delegation_off() {
    ultracode_through_acp(false).await;
}

#[test]
fn ultracode_is_an_ordinary_word_in_scripts() {
    let server = MockLlmServer::start_texts(vec![text("done")]);
    let fixture = tui_fixture("ultracode-exec", &server, "manual");
    let output = fixture.run_exec(&["ultracode the parser"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(latest_user_message(&server), "ultracode the parser");
}

#[test]
fn ultracode_trigger_is_stripped_from_model_requests_and_kept_in_history() {
    let server = MockLlmServer::start_texts(vec![
        text("news reply"),
        text("bare reply"),
        text("colon reply"),
        text("code reply"),
        text("dismissed reply"),
    ]);
    let fixture = tui_fixture("ultracode-stripped", &server, "manual");
    let mut pty = fixture.spawn_tui(100, 30);
    wait_for(&mut pty, "Quick Start");
    for (prompt, answer) in [
        ("ultracode news today", "news reply"),
        ("ultracode", "bare reply"),
        ("ultracode: fix X", "colon reply"),
        ("ultracode explain `ultracode` handling", "code reply"),
    ] {
        pty.write(&format!("{prompt}\r")).unwrap();
        wait_for_screen(
            &mut pty,
            |screen| screen.contains(answer) && !status_line(screen).contains("running"),
            answer,
        );
    }
    pty.write("ultracode").unwrap();
    wait_for(&mut pty, "backspace turns it off");
    pty.write("\x7f").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("backspace turns it off"),
        "ultracode dismissed",
    );
    pty.write("\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("dismissed reply") && !status_line(screen).contains("running"),
        "dismissed reply",
    );

    let screen = pty.screen_text();
    for shown in [
        "▶ ultracode news today",
        "▶ ultracode",
        "▶ ultracode: fix X",
        "▶ ultracode explain `ultracode` handling",
    ] {
        assert!(screen.contains(shown), "missing {shown:?} in\n{screen}");
    }
    pty.write("/tree\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("lh › tree") && screen.contains("ultracode news today"),
        "history preserves ultracode news today",
    );

    let requests = server.captured_json_requests();
    assert_eq!(requests.len(), 5);
    let news = last_user_message(&requests[0]);
    assert!(
        news.starts_with(&format!("news today\n\n{INSTRUCTION}\n")),
        "{news:?}"
    );
    let bare = last_user_message(&requests[1]);
    assert!(
        bare.starts_with(INSTRUCTION) && !bare.starts_with('\n'),
        "{bare:?}"
    );
    let colon = last_user_message(&requests[2]);
    assert!(
        colon.starts_with(&format!("fix X\n\n{INSTRUCTION}\n")),
        "{colon:?}"
    );
    let with_code = last_user_message(&requests[3]);
    assert!(
        with_code.starts_with(&format!("explain `ultracode` handling\n\n{INSTRUCTION}\n")),
        "{with_code:?}"
    );
    let dismissed = last_user_message(&requests[4]);
    assert_eq!(dismissed, "ultracode");
}

#[tokio::test]
async fn ultracode_preserves_fenced_code_and_cleans_separators_and_lines() {
    let fixture = TestFixture::new("ultracode-multiline-strip");
    fixture.suppress_official_extensions();
    let cases = [
        ("ultracode, fix the bug", "fix the bug"),
        ("fix the bug ultracode", "fix the bug"),
        ("use ultracode to fix X", "use to fix X"),
        (
            "first paragraph\n\nultracode\n\nsecond paragraph",
            "first paragraph\n\nsecond paragraph",
        ),
        (
            "ultracode explain this:\n```\nultracode\n```",
            "explain this:\n```\nultracode\n```",
        ),
    ];
    let server = MockLlmServer::start_texts(vec![text("ok"); cases.len()]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let opened = client
        .call(
            "session/new",
            json!({
                "cwd": fixture.root,
                "mcpServers": [],
                "_meta": { "acpc/nativeDelegation": true }
            }),
            |_, _| json!({}),
        )
        .await;
    let session = opened["result"]["sessionId"].as_str().expect("session id");
    for (typed, _) in cases {
        client
            .call(
                "session/prompt",
                json!({ "sessionId": session, "prompt": [{ "type": "text", "text": typed }] }),
                |_, _| json!({}),
            )
            .await;
    }

    let requests = server.captured_json_requests();
    assert_eq!(requests.len(), cases.len());
    for (request, (_, expected_body)) in requests.iter().zip(cases) {
        let sent = last_user_message(request);
        assert!(
            sent.starts_with(&format!("{expected_body}\n\n{INSTRUCTION}\n")),
            "expected {expected_body:?}, got {sent:?}"
        );
    }
    let _ = client.child.kill().await;
}
