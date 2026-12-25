use std::fs;

use lh_e2e::{
    acp_client::AcpClient,
    fixtures::TestFixture,
    mock_llm::{
        MockLlmServer, MockTurnReply, claude_refuses_replayed_thinking, claude_reply, claude_text,
        claude_thinking, claude_tool_use,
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
        let server = MockLlmServer::start_texts(replies);
        let source = fixture.write_extension(
            "mock-claude",
            &format!("name = \"mockclaude\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"{}\"\nformat = \"messages\"\n[provider.auth]\nkind = \"none\"\n[[provider.models]]\nid = \"claude\"\ncontext_window = 32768\ninput_image = false\n", server.base_url()),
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
