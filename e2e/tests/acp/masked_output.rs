use std::fs;

use lh_e2e::{
    fixtures::TestFixture,
    mock_llm::{MockLlmServer, MockTurnReply},
};
use serde_json::{Value, json};

use super::acp_prompt_text;

fn text(text: String) -> MockTurnReply {
    MockTurnReply::Text { text, delay_ms: 0 }
}

fn read(call_id: &str) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "read".to_owned(),
        args: json!({ "path": "notes.txt" }),
    }
}

fn is_masked(request: &Value) -> bool {
    request["messages"]
        .to_string()
        .contains("Tool output masked")
}

#[tokio::test]
async fn old_tool_output_is_masked_only_when_that_saves_more_than_it_sends_again() {
    let fixture = TestFixture::new("masked-output");
    fixture.suppress_official_extensions();
    fs::write(fixture.root.join("notes.txt"), "a note\n".repeat(600)).unwrap();
    let server = MockLlmServer::start_texts(vec![
        read("read-1"),
        text("a long answer ".repeat(600)),
        text("second answer".to_owned()),
        read("read-2"),
        read("read-3"),
        read("read-4"),
        text("third answer".to_owned()),
        text("fourth answer".to_owned()),
        text("fifth answer".to_owned()),
    ]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    for prompt in ["first", "second", "third", "fourth", "fifth"] {
        acp_prompt_text(&mut client, &session_id, prompt).await;
    }
    let requests = server.captured_json_requests();
    assert_eq!(requests.len(), 9);
    let masked: Vec<bool> = requests.iter().map(is_masked).collect();
    assert_eq!(
        masked,
        [false, false, false, false, false, false, false, false, true],
        "the small first output has to wait for the large ones"
    );
}
