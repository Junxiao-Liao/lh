use std::time::Duration;

use lh_e2e::{
    fixtures::TestFixture,
    mock_llm::{MockLlmServer, MockTurnReply},
    pty::{Pty, line_containing, status_line, wait_for, wait_for_screen},
};
use serde_json::{Value, json};

use super::submit_prompt;

fn reply(text: &str, input_tokens: u64) -> MockTurnReply {
    let frame = json!({
        "choices": [{ "delta": { "content": text }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": input_tokens, "completion_tokens": 10 }
    });
    MockTurnReply::Raw {
        content_type: "text/event-stream",
        payload: format!("data: {frame}\n\ndata: [DONE]\n\n"),
    }
}

fn conversation(request: &Value) -> String {
    request["messages"].to_string()
}

fn appears_in_order(text: &str, parts: &[&str]) -> bool {
    let positions: Vec<Option<usize>> = parts.iter().map(|part| text.find(part)).collect();
    positions.iter().all(Option::is_some) && positions.is_sorted()
}

fn rewind_to(pty: &mut Pty, entry: &str) {
    pty.write("/tree\r").unwrap();
    let mut screen = wait_for(pty, "Conversation Tree");
    for _ in 0..20 {
        if line_containing(&screen, entry).is_some_and(|line| line.contains('▶')) {
            break;
        }
        pty.write("\x1b[A").unwrap();
        pty.read_for(Duration::from_millis(100));
        screen = pty.screen_text();
    }
    pty.write("\r").unwrap();
    wait_for_screen(
        pty,
        |screen| !screen.contains("Conversation Tree") && screen.contains("conversation rewound"),
        "rewound",
    );
}

fn summary() -> MockTurnReply {
    MockTurnReply::Text {
        text: "SHORT_SUMMARY".to_owned(),
        delay_ms: 0,
    }
}

fn compact_after_two_turns(
    fixture: &TestFixture,
    later_replies: [&str; 2],
) -> (MockLlmServer, Pty) {
    let early_reply = format!("EARLY_REPLY {}", "early context ".repeat(600));
    let before = [
        reply(&early_reply, 100),
        reply("RECENT_REPLY", 2_200),
        summary(),
    ];
    let after = later_replies.map(|text| reply(text, 200));
    let server = MockLlmServer::start_texts(before.into_iter().chain(after).collect());
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(120, 40);
    wait_for(&mut pty, "Quick Start");
    submit_prompt(&mut pty, "EARLY_PROMPT", "early context");
    submit_prompt(&mut pty, "RECENT_PROMPT", "RECENT_REPLY");
    pty.write("/compact\r\r").unwrap();
    wait_for(&mut pty, "compacted · above summarized");
    (server, pty)
}

fn assert_only_the_early_turn_is_summarized(request: &Value) {
    let text = conversation(request);
    assert!(
        appears_in_order(
            &text,
            &[
                "SHORT_SUMMARY",
                "RECENT_PROMPT",
                "RECENT_REPLY",
                "NEXT_PROMPT"
            ]
        ) && !text.contains("EARLY_"),
        "the latest messages are not sent any more: {text}"
    );
}

#[test]
fn a_compaction_keeps_the_latest_messages_and_can_be_rewound() {
    let fixture = TestFixture::new("compaction-latest-messages");
    let (server, mut pty) = compact_after_two_turns(&fixture, ["NEXT_REPLY", "REWOUND_REPLY"]);
    submit_prompt(&mut pty, "NEXT_PROMPT", "NEXT_REPLY");
    assert_only_the_early_turn_is_summarized(&server.recorded_json_requests()[3]);

    rewind_to(&mut pty, "RECENT_REPLY");
    submit_prompt(&mut pty, "REWOUND_PROMPT", "REWOUND_REPLY");
    let rewound = conversation(&server.recorded_json_requests()[4]);
    assert!(
        appears_in_order(
            &rewound,
            &[
                "EARLY_PROMPT",
                "EARLY_REPLY",
                "RECENT_PROMPT",
                "RECENT_REPLY",
                "REWOUND_PROMPT"
            ]
        ) && !rewound.contains("SHORT_SUMMARY")
            && !rewound.contains("NEXT_"),
        "the messages before the compaction are missing: {rewound}"
    );
}

#[test]
fn a_copied_session_keeps_the_latest_messages_of_a_compaction() {
    let fixture = TestFixture::new("compaction-copied-session");
    let (server, mut pty) = compact_after_two_turns(&fixture, ["NEXT_REPLY", "UNUSED_REPLY"]);
    pty.write("/fork\r\r").unwrap();
    wait_for(&mut pty, "copied session");
    submit_prompt(&mut pty, "NEXT_PROMPT", "NEXT_REPLY");
    assert_only_the_early_turn_is_summarized(&server.recorded_json_requests()[3]);
}

#[test]
fn a_running_compaction_is_shown_and_can_be_stopped_and_repeated() {
    let fixture = TestFixture::new("compaction-stopped");
    let server = MockLlmServer::start_texts(vec![
        reply(&"early context ".repeat(600), 100),
        reply("RECENT_REPLY", 2_200),
        MockTurnReply::Text {
            text: "LATE_SUMMARY".to_owned(),
            delay_ms: 20_000,
        },
        summary(),
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(120, 40);
    wait_for(&mut pty, "Quick Start");
    submit_prompt(&mut pty, "EARLY_PROMPT", "early context");
    submit_prompt(&mut pty, "RECENT_PROMPT", "RECENT_REPLY");
    pty.write("/compact\r\r").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| {
            status_line(screen).contains("running · esc stop")
                && server.recorded_json_requests().len() == 3
        },
        "the running compaction",
    );
    pty.write("\x1b").unwrap();
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("compaction stopped") && !status_line(screen).contains("running"),
        "the stopped compaction",
    );
    pty.write("/compact\r\r").unwrap();
    wait_for(&mut pty, "compacted · above summarized");
}

#[test]
fn a_model_with_a_declared_window_is_compacted_before_the_window_is_full() {
    let fixture = TestFixture::new("compaction-declared-window");
    let server = MockLlmServer::start_texts(vec![
        reply(&"early context ".repeat(3_000), 8_000),
        reply("RECENT_REPLY", 25_000),
        summary(),
        reply("NEXT_REPLY", 6_000),
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(120, 40);
    wait_for(&mut pty, "Quick Start");
    submit_prompt(&mut pty, "EARLY_PROMPT", "early context");
    pty.write("RECENT_PROMPT\r").unwrap();
    wait_for(&mut pty, "compacted · above summarized");
    submit_prompt(&mut pty, "NEXT_PROMPT", "NEXT_REPLY");
    wait_for(&mut pty, "ctx 18% 6k/33k");
}

#[test]
fn the_latest_answer_is_counted_once_before_a_compaction() {
    let fixture = TestFixture::new("compaction-latest-answer");
    let server = MockLlmServer::start_texts(vec![
        reply(&"early context ".repeat(3_000), 12_000),
        reply("RECENT_REPLY", 13_000),
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(120, 40);
    wait_for(&mut pty, "Quick Start");
    submit_prompt(&mut pty, "EARLY_PROMPT", "early context");
    submit_prompt(&mut pty, "RECENT_PROMPT", "RECENT_REPLY");
    let requests = server.recorded_json_requests();
    assert!(
        conversation(&requests[1]).contains("EARLY_PROMPT"),
        "a conversation that fills a third of the window was compacted"
    );
}

#[test]
fn an_answer_limit_as_large_as_the_window_leaves_room_for_the_conversation() {
    let fixture = TestFixture::new("compaction-large-answer-limit");
    let server = MockLlmServer::start_texts(vec![
        reply(&"early context ".repeat(3_000), 12_000),
        reply("RECENT_REPLY", 18_000),
        summary(),
    ]);
    fixture.suppress_official_extensions();
    fixture.install_provider(
        "mockprov",
        "mock",
        &server.base_url(),
        "[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\noutput_limit = 32768\ninput_image = false\n",
        None,
    );
    fixture.configure_model_blocking("mock/m1");
    let mut pty = fixture.spawn_tui(120, 40);
    wait_for(&mut pty, "Quick Start");
    submit_prompt(&mut pty, "EARLY_PROMPT", "early context");
    submit_prompt(&mut pty, "RECENT_PROMPT", "RECENT_REPLY");
    wait_for(&mut pty, "compacted · above summarized");
    let requests = server.recorded_json_requests();
    assert!(
        conversation(&requests[1]).contains("EARLY_PROMPT"),
        "the first turn was compacted although the window was mostly free"
    );
}

#[test]
fn the_context_share_is_shown_in_new_and_resumed_sessions() {
    let fixture = TestFixture::new("context-share");
    let server = MockLlmServer::start_texts(vec![
        reply("FIRST_REPLY", 6_000),
        reply("SECOND_REPLY", 12_000),
        reply("THIRD_REPLY", 18_000),
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(120, 40);
    wait_for(&mut pty, "Quick Start");
    submit_prompt(&mut pty, "FIRST_PROMPT", "FIRST_REPLY");
    wait_for(&mut pty, "ctx 18% 6k/33k");
    pty.write("/new\r").unwrap();
    wait_for(&mut pty, "Quick Start");
    submit_prompt(&mut pty, "SECOND_PROMPT", "SECOND_REPLY");
    wait_for(&mut pty, "ctx 37% 12k/33k");
    pty.write("/resume\r").unwrap();
    wait_for(&mut pty, "FIRST_PROMPT");
    pty.write("FIRST_PROMPT\r").unwrap();
    wait_for(&mut pty, "FIRST_REPLY");
    submit_prompt(&mut pty, "THIRD_PROMPT", "THIRD_REPLY");
    wait_for(&mut pty, "ctx 55% 18k/33k");
}
