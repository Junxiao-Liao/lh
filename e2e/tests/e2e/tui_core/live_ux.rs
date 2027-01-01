use std::fs;
use std::time::{Duration, Instant};

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{GatedStreamingChatServer, MockLlmServer, MockTurnReply};
use lh_e2e::pty::{
    mouse_click, mouse_wheel_up, status_line, text_position, wait_for, wait_for_screen,
};
use serde_json::json;

use super::configured_fixture;

#[test]
fn brief_mode_live_thought_header_clicks_to_expand_and_persists_across_commit() {
    let fixture = TestFixture::new("live-thought-expand");
    let thinking = (1..=6)
        .map(|i| format!("LIVE_THOUGHT_LINE_{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let (server, release) = GatedStreamingChatServer::start_thinking(
        &thinking,
        "FINAL_EXPANDED_ANSWER",
        "FOLLOWUP".to_owned(),
    );
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(100, 32);
    wait_for(&mut pty, "Quick Start");
    assert!(status_line(&pty.screen_text()).contains("brief"));

    pty.write("THINK_NOW\r").unwrap();
    let collapsed = wait_for_screen(
        &mut pty,
        |s| s.contains("▸ thought (") && status_line(s).contains("running"),
        "collapsed live thought header while streaming",
    );
    let (tx, ty) = text_position(&collapsed, "▸ thought (").unwrap();
    mouse_click(&mut pty, tx, ty);
    let expanded = wait_for_screen(
        &mut pty,
        |s| s.contains("▾ thinking") && s.contains("LIVE_THOUGHT_LINE_6"),
        "expanded live thinking body after click",
    );
    assert!(expanded.contains("LIVE_THOUGHT_LINE_1"));
    release.send(()).unwrap();
    let committed = wait_for_screen(
        &mut pty,
        |s| s.contains("FINAL_EXPANDED_ANSWER") && !status_line(s).contains("running"),
        "committed reply keeps thought expanded",
    );
    assert!(committed.contains("▾ thinking") && committed.contains("LIVE_THOUGHT_LINE_6"));
}

#[test]
fn legacy_word_delete_fallbacks_and_config_popup_keep_full_labels() {
    let fixture = configured_fixture("legacy-word-delete");
    let cases = [
        ("alpha beta gamma", "\x17", "X", "alpha beta X", "gammaX"),
        ("alpha beta gamma", "\x08", "X", "alpha beta X", "gammaX"),
        (
            "alpha beta gamma",
            "\x1b[1;5D\x1bd",
            "X",
            "alpha beta X",
            "Xgamma",
        ),
    ];
    for (initial, keys, inserted, expected, rejected) in cases {
        let mut pty = fixture.open_workspace();
        pty.write(initial).unwrap();
        wait_for(&mut pty, initial);
        pty.write(keys).unwrap();
        pty.write(inserted).unwrap();
        let screen = wait_for(&mut pty, expected);
        assert!(
            !screen.contains(rejected),
            "legacy fallback failed: {screen:?}"
        );
    }

    let mut pty = fixture.spawn_tui(120, 34);
    wait_for(&mut pty, "Quick Start");
    pty.write("/config\r").unwrap();
    let config_screen = wait_for(&mut pty, "API format");
    for line in config_screen.lines() {
        assert!(
            !line.contains("…"),
            "unexpected ellipsis truncation in config: {line:?}"
        );
    }
}

const SINGLE_AGENT: &str = "
local res = agent{prompt = 'inspect note', label = 'thinking helper'}
return type(res) == 'table' and res.status or res";

fn call_workflow() -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: "call-workflow".to_owned(),
        name: "dynamic_workflow".to_owned(),
        args: json!({
            "name": "think-check",
            "script": SINGLE_AGENT,
            "arguments": {}
        }),
    }
}

fn child_thinking_then_read() -> MockTurnReply {
    let thinking = (1..=10)
        .map(|i| format!("CHILD_THOUGHT_{i:02}"))
        .collect::<Vec<_>>()
        .join("\n");
    let body = (1..=8)
        .map(|i| format!("CHILD_BODY_{i:02}"))
        .collect::<Vec<_>>()
        .join("\n");
    let event1 = json!({
        "choices": [{
            "delta": { "reasoning_content": thinking },
            "finish_reason": null
        }]
    });
    let event2 = json!({
        "choices": [{
            "delta": { "content": body },
            "finish_reason": null
        }]
    });
    let event3 = json!({
        "choices": [{
            "delta": {
                "tool_calls": [{
                    "index": 0,
                    "id": "call-read",
                    "function": { "name": "read", "arguments": "{\"path\":\"note.txt\"}" }
                }]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": { "prompt_tokens": 12, "completion_tokens": 12 }
    });
    MockTurnReply::Raw {
        content_type: "text/event-stream",
        payload: format!("data: {event1}\n\ndata: {event2}\n\ndata: {event3}\n\ndata: [DONE]\n\n"),
    }
}

fn open_running_child_view(fixture: &TestFixture, server: &MockLlmServer) -> lh_e2e::pty::Pty {
    let mut pty = fixture.spawn_tui(100, 36);
    wait_for(&mut pty, "Quick Start");
    pty.write("run helper\r").unwrap();
    server.wait_for_requests(3, Duration::from_secs(20));

    wait_for(&mut pty, "think-check");
    pty.write("\x1b[B").unwrap();
    wait_for(&mut pty, "enter open");
    pty.write("\r").unwrap();
    wait_for(&mut pty, "thinking helper");
    pty.write("\x1b[F").unwrap();
    wait_for(&mut pty, "enter open");
    pty.write("\r").unwrap();
    pty
}

fn assert_thinking_stays_expanded(pty: &mut lh_e2e::pty::Pty, duration: Duration) {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        pty.read_for(Duration::from_millis(100));
        let screen = pty.screen_text();
        assert!(
            screen.contains("▾ thinking") && !screen.contains("▸ thought ("),
            "expanded thinking auto-folded during refresh:\n{screen}"
        );
        assert!(
            screen.contains("CHILD_THOUGHT_10"),
            "expanded thinking body disappeared during refresh:\n{screen}"
        );
    }
}

fn scroll_child_to_top(pty: &mut lh_e2e::pty::Pty) -> usize {
    pty.resize(100, 18).unwrap();
    let resized = wait_for_screen(
        pty,
        |s| {
            s.lines().count() == 18
                && s.contains("[read-only]")
                && s.contains("CHILD_FINAL_DONE")
                && s.contains('┃')
        },
        "child view resizes to 18 rows",
    );
    let (scroll_x, scroll_y) = text_position(&resized, "CHILD_FINAL_DONE").unwrap();
    for _ in 0..12 {
        mouse_wheel_up(pty, scroll_x, scroll_y);
    }
    let pinned = wait_for_screen(
        pty,
        |s| {
            s.contains("▶ inspect note")
                && s.contains("CHILD_THOUGHT_01")
                && s.contains("Jump to bottom")
                && status_line(s).contains("running")
        },
        "child view scrolls to top while running",
    );
    text_position(&pinned, "CHILD_THOUGHT_01").unwrap().1
}

#[test]
fn subagent_expanded_thinking_and_scroll_survive_refresh_and_completion() {
    let server = MockLlmServer::start_texts(vec![
        call_workflow(),
        child_thinking_then_read(),
        MockTurnReply::GatedPartialText {
            prefix: "CHILD_FINAL_DONE".to_owned(),
        },
        MockTurnReply::Text {
            text: "PARENT_DONE".to_owned(),
            delay_ms: 0,
        },
    ]);
    let fixture = TestFixture::new("subagent-view-fold-scroll");
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_scoped_value("approval.mode", "yolo", WriteScope::Project);
    fs::write(fixture.root.join("note.txt"), "child note contents\n").unwrap();

    let mut pty = open_running_child_view(&fixture, &server);
    let child_screen = wait_for_screen(
        &mut pty,
        |s| {
            s.contains("[read-only]")
                && s.contains("▸ thought (")
                && s.contains("CHILD_BODY_08")
                && s.contains("note.txt")
        },
        "running child view shows collapsed thought",
    );
    let (tx, ty) = text_position(&child_screen, "▸ thought (").unwrap();
    mouse_click(&mut pty, tx, ty);
    wait_for_screen(
        &mut pty,
        |s| s.contains("▾ thinking") && s.contains("CHILD_THOUGHT_10"),
        "child thought expands after click",
    );

    assert_thinking_stays_expanded(&mut pty, Duration::from_millis(2200));
    let pinned_row = scroll_child_to_top(&mut pty);

    server.release_holds();
    let _ = wait_for_screen(
        &mut pty,
        |s| !status_line(s).contains("running"),
        "child finishes",
    );
    pty.read_for(Duration::from_millis(600));
    let settled = pty.screen_text();
    assert!(
        settled.contains("▾ thinking") && !settled.contains("▸ thought ("),
        "expanded thinking folded after child completion:\n{settled}"
    );
    assert!(
        settled.contains("Jump to bottom"),
        "scroll snapped to bottom after child completion:\n{settled}"
    );
    assert_eq!(
        text_position(&settled, "CHILD_THOUGHT_01").map(|(_, row)| row),
        Some(pinned_row),
        "scroll position shifted after child completion:\n{settled}"
    );

    pty.write("\x1b").unwrap();
    let workflow_screen = wait_for_screen(
        &mut pty,
        |s| s.contains("completed · 1/1 agents"),
        "workflow overlay refreshed behind child view",
    );
    assert!(
        workflow_screen.contains("thinking helper"),
        "{workflow_screen}"
    );
}
