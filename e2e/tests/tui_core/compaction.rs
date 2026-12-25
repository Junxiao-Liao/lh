use std::time::Duration;

use lh_e2e::{
    fixtures::TestFixture,
    mock_llm::{MockLlmServer, MockTurnReply},
    pty::{Pty, line_containing, wait_for, wait_for_screen},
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

#[test]
fn a_compaction_keeps_the_latest_messages_and_can_be_rewound() {
    let fixture = TestFixture::new("compaction-latest-messages");
    let early_reply = format!("EARLY_REPLY {}", "early context ".repeat(600));
    let server = MockLlmServer::start_texts(vec![
        reply(&early_reply, 100),
        reply("RECENT_REPLY", 2_200),
        MockTurnReply::Text {
            text: "SHORT_SUMMARY".to_owned(),
            delay_ms: 0,
        },
        reply("THIRD_REPLY", 200),
        reply("REWOUND_REPLY", 2_300),
    ]);
    fixture.configured_mock_server(&server.base_url());
    let mut pty = fixture.spawn_tui(120, 40);
    wait_for(&mut pty, "Quick Start");
    submit_prompt(&mut pty, "EARLY_PROMPT", "early context");
    submit_prompt(&mut pty, "RECENT_PROMPT", "RECENT_REPLY");
    pty.write("/compact\r\r").unwrap();
    wait_for(&mut pty, "compacted · above summarized");
    submit_prompt(&mut pty, "THIRD_PROMPT", "THIRD_REPLY");
    let compacted = conversation(&server.recorded_json_requests()[3]);
    assert!(
        appears_in_order(
            &compacted,
            &[
                "SHORT_SUMMARY",
                "RECENT_PROMPT",
                "RECENT_REPLY",
                "THIRD_PROMPT"
            ]
        ) && !compacted.contains("EARLY_"),
        "the latest messages are not sent any more: {compacted}"
    );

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
            && !rewound.contains("THIRD_"),
        "the messages before the compaction are missing: {rewound}"
    );
}
