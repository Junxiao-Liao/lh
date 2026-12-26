use std::fs;

use lh_e2e::{
    acp_client::AcpClient,
    fixtures::TestFixture,
    mock_llm::{MockLlmServer, MockTurnReply},
};
use serde_json::{Value, json};

use super::acp_prompt_text;

fn reply_using(delta: &Value, finish_reason: &str, prompt_tokens: u64) -> MockTurnReply {
    let frame = json!({
        "choices": [{ "delta": delta, "finish_reason": finish_reason }],
        "usage": { "prompt_tokens": prompt_tokens, "completion_tokens": 10 }
    });
    MockTurnReply::Raw {
        content_type: "text/event-stream",
        payload: format!("data: {frame}\n\ndata: [DONE]\n\n"),
    }
}

fn read_using(prompt_tokens: u64) -> MockTurnReply {
    reply_using(
        &json!({ "tool_calls": [{
            "index": 0,
            "id": "read-1",
            "function": { "name": "read", "arguments": "{\"path\":\"notes.txt\"}" }
        }] }),
        "tool_calls",
        prompt_tokens,
    )
}

async fn client_with(fixture: &TestFixture, server: &MockLlmServer) -> AcpClient {
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fs::write(fixture.root.join("notes.txt"), "a note\n").unwrap();
    fixture.spawn_acp().await
}

fn told_context_use(client: &AcpClient) -> Vec<(u64, u64)> {
    client
        .notifications
        .iter()
        .map(|message| &message["params"]["update"])
        .filter(|update| update["sessionUpdate"] == "usage_update")
        .filter_map(|update| Some((update["used"].as_u64()?, update["size"].as_u64()?)))
        .collect()
}

#[tokio::test]
async fn the_context_use_is_told_after_every_step_of_a_turn() {
    for version in [1, 2] {
        let server = MockLlmServer::start_texts(vec![
            read_using(2_000),
            reply_using(&json!({ "content": "done" }), "stop", 3_000),
        ]);
        let fixture = TestFixture::new(&format!("acp-context-use-v{version}"));
        let mut client = client_with(&fixture, &server).await;
        if version == 1 {
            client.initialize_v1().await;
        } else {
            client.initialize_v2().await;
        }
        let session = client.new_session(&fixture.root).await;
        acp_prompt_text(&mut client, &session, "read the notes").await;
        if version == 2 {
            client.wait_v2_turn_end().await;
        }
        let told = told_context_use(&client);
        assert!(told.contains(&(2_010, 32_768)), "v{version}: {told:?}");
        let _ = client.child.kill().await;
    }
}

#[tokio::test]
async fn a_long_message_is_answered_after_the_summary_it_makes_necessary() {
    let long_answer = "many words of an answer ".repeat(1_600);
    let server = MockLlmServer::start_texts(vec![
        reply_using(&json!({ "content": long_answer }), "stop", 5_000),
        reply_using(&json!({ "content": "SHORT_SUMMARY" }), "stop", 100),
        reply_using(&json!({ "content": "done" }), "stop", 100),
    ]);
    let fixture = TestFixture::new("acp-long-message");
    let mut client = client_with(&fixture, &server).await;
    client.initialize_v1().await;
    let session = client.new_session(&fixture.root).await;
    acp_prompt_text(&mut client, &session, "question").await;
    let long_message = format!("LONG_MESSAGE {}", "words to read ".repeat(4_000));
    let response = acp_prompt_text(&mut client, &session, &long_message).await;
    assert_eq!(response["result"]["stopReason"], "end_turn", "{response}");
    let requests = server.recorded_json_requests();
    assert_eq!(requests.len(), 3);
    let answered = requests[2]["messages"].to_string();
    assert!(
        answered.contains("SHORT_SUMMARY") && answered.contains("LONG_MESSAGE"),
        "{answered}"
    );
    let _ = client.child.kill().await;
}
