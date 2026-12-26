use std::fs;

use lh_e2e::{
    acp_client::AcpClient,
    fixtures::TestFixture,
    mock_llm::{
        MockLlmServer, MockTurnReply, claude_refuses_replayed_thinking, claude_reply,
        claude_reply_stopped_by, claude_text, claude_thinking, claude_tool_use,
    },
};
use serde_json::{Value, json};

use super::acp_prompt_text;

struct ClaudeSession {
    server: MockLlmServer,
    client: AcpClient,
    session_id: String,
}

impl ClaudeSession {
    async fn start(fixture: &TestFixture, replies: Vec<MockTurnReply>) -> Self {
        fixture.suppress_official_extensions();
        fs::write(fixture.root.join("notes.txt"), "a note\n").unwrap();
        let catalog = json!({
            "data": [{
                "type": "model",
                "id": "claude",
                "display_name": "Claude",
                "max_input_tokens": 32_768,
                "max_tokens": 4_000
            }]
        });
        let server = MockLlmServer::start_with_catalog(replies, "ALLOW", Some(catalog));
        let source = fixture.write_extension(
            "mock-claude",
            &format!("name = \"mockclaude\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"{}\"\nformat = \"messages\"\ncatalog_url = \"{}/catalog\"\ncatalog_reader = \"openai-list\"\n[provider.auth]\nkind = \"none\"\n", server.base_url(), server.base_url()),
            "return {}\n",
        );
        fixture.install_extension(&source, Some("mockclaude"));
        fixture.configure_model("mock/claude").await;
        let mut client = fixture.spawn_acp().await;
        client.initialize_v1().await;
        let session_id = client.new_session(&fixture.root).await;
        Self {
            server,
            client,
            session_id,
        }
    }

    async fn prompt(&mut self, text: &str) {
        let response = acp_prompt_text(&mut self.client, &self.session_id, text).await;
        assert_eq!(response["result"]["stopReason"], "end_turn", "{response}");
    }

    fn sent_messages(&self) -> Vec<String> {
        self.server
            .captured_json_requests()
            .iter()
            .map(|request| request["messages"].to_string())
            .collect()
    }
}

fn read_notes(id: &str) -> Value {
    claude_tool_use(id, "read", &json!({ "path": "notes.txt" }))
}

#[tokio::test]
async fn refused_thinking_is_left_out_and_the_turn_goes_on() {
    let fixture = TestFixture::new("claude-refused-thinking");
    let mut session = ClaudeSession::start(
        &fixture,
        vec![
            claude_reply(
                10,
                &[claude_thinking("SIGNATURE_ONE"), read_notes("read-1")],
            ),
            claude_refuses_replayed_thinking(),
            claude_reply(
                10,
                &[claude_thinking("SIGNATURE_TWO"), read_notes("read-2")],
            ),
            claude_reply(10, &[claude_text("done")]),
        ],
    )
    .await;
    session.prompt("read the notes").await;

    let sent = session.sent_messages();
    let signatures: Vec<[bool; 2]> = sent
        .iter()
        .map(|messages| ["SIGNATURE_ONE", "SIGNATURE_TWO"].map(|name| messages.contains(name)))
        .collect();
    assert_eq!(
        signatures,
        [[false, false], [true, false], [false, false], [false, true]],
        "{sent:#?}"
    );
}

#[tokio::test]
async fn a_side_question_is_answered_although_the_thinking_is_refused() {
    let fixture = TestFixture::new("claude-side-question");
    let mut session = ClaudeSession::start(
        &fixture,
        vec![
            claude_reply(10, &[claude_thinking("SIGNATURE"), claude_text("done")]),
            claude_refuses_replayed_thinking(),
            claude_reply(10, &[claude_text("SIDE_ANSWER")]),
        ],
    )
    .await;
    session.prompt("read the notes").await;
    session.prompt("/btw what did you read").await;

    let sent = session.sent_messages();
    let is_replayed: Vec<bool> = sent
        .iter()
        .map(|messages| messages.contains("SIGNATURE"))
        .collect();
    assert_eq!(is_replayed, [false, true, false], "{sent:#?}");
}

#[tokio::test]
async fn a_compaction_leaves_out_the_thinking_of_the_messages_that_it_keeps() {
    let fixture = TestFixture::new("claude-compacted-thinking");
    let long_reply = format!("EARLY_REPLY {}", "early context ".repeat(600));
    let mut session = ClaudeSession::start(
        &fixture,
        vec![
            claude_reply(100, &[claude_text(&long_reply)]),
            claude_reply(
                2_200,
                &[
                    claude_thinking("SIGNATURE_ONE"),
                    claude_text("RECENT_REPLY"),
                ],
            ),
            claude_reply(2_200, &[claude_text("SHORT_SUMMARY")]),
            claude_reply(200, &[claude_text("done")]),
        ],
    )
    .await;
    for prompt in ["early prompt", "recent prompt", "/compact", "next prompt"] {
        session.prompt(prompt).await;
    }

    let sent = session.sent_messages().pop().unwrap();
    assert!(
        sent.contains("SHORT_SUMMARY") && sent.contains("RECENT_REPLY"),
        "{sent}"
    );
    assert!(
        !sent.contains("SIGNATURE_ONE"),
        "the messages before this thinking are gone: {sent}"
    );
}

fn marked_paths(value: &Value, path: &str) -> Vec<String> {
    let children: Vec<(String, &Value)> = match value {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), item))
            .collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, item)| (name.clone(), item))
            .collect(),
        _ => Vec::new(),
    };
    children
        .into_iter()
        .flat_map(|(name, item)| match name.as_str() {
            "cache_control" => vec![path.to_owned()],
            _ => marked_paths(item, &format!("{path}/{name}")),
        })
        .collect()
}

#[tokio::test]
async fn every_request_marks_where_the_next_one_can_reuse_it() {
    let fixture = TestFixture::new("claude-cache-marks");
    let mut session = ClaudeSession::start(
        &fixture,
        vec![
            claude_reply(10, &[claude_thinking("SIGNATURE"), read_notes("read-1")]),
            claude_reply(10, &[claude_text("")]),
            claude_reply(10, &[claude_text("done")]),
        ],
    )
    .await;
    session.prompt("read the notes").await;
    session.prompt("go on").await;

    let requests = session.server.captured_json_requests();
    let marked: Vec<Vec<String>> = requests
        .iter()
        .map(|request| marked_paths(&request["messages"], ""))
        .collect();
    assert_eq!(
        marked,
        [
            vec!["/0/content/0"],
            vec!["/0/content/0", "/2/content/0"],
            vec!["/0/content/0", "/3/content/0"],
        ],
        "{requests:#?}"
    );
    for request in &requests {
        let last_tool = request["tools"].as_array().unwrap().len() - 1;
        assert_eq!(
            marked_paths(&request["tools"], ""),
            [format!("/{last_tool}")]
        );
        assert_eq!(marked_paths(&request["system"], "").len(), 1);
    }
}

#[tokio::test]
async fn the_limits_in_the_claude_model_list_are_used() {
    let fixture = TestFixture::new("claude-limits");
    let mut session = ClaudeSession::start(
        &fixture,
        vec![
            claude_reply(8_000, &[claude_text(&"early context ".repeat(3_000))]),
            claude_reply(26_000, &[claude_text("RECENT_REPLY")]),
            claude_reply(26_000, &[claude_text("SHORT_SUMMARY")]),
            claude_reply(6_000, &[claude_text("done")]),
        ],
    )
    .await;
    for prompt in ["early prompt", "recent prompt", "next prompt"] {
        session.prompt(prompt).await;
    }

    let requests = session.server.captured_json_requests();
    assert_eq!(requests.len(), 4, "the full context has to be compacted");
    assert!(requests[3].to_string().contains("SHORT_SUMMARY"));
    for request in &requests {
        assert_eq!(request["max_tokens"], 4_000);
    }
}

#[tokio::test]
async fn an_answer_that_fills_the_window_is_repeated_after_a_summary() {
    let fixture = TestFixture::new("claude-window-filled");
    let mut session = ClaudeSession::start(
        &fixture,
        vec![
            claude_reply(10, &[read_notes("read-1")]),
            claude_reply_stopped_by(
                10,
                &[claude_text("half an ans")],
                "model_context_window_exceeded",
            ),
            claude_reply(10, &[claude_text("SHORT_SUMMARY")]),
            claude_reply(10, &[claude_text("done")]),
        ],
    )
    .await;
    session.prompt("read the notes").await;
    let sent = session.sent_messages();
    assert_eq!(sent.len(), 4, "{sent:?}");
    assert!(sent[3].contains("SHORT_SUMMARY"), "{}", sent[3]);
}
