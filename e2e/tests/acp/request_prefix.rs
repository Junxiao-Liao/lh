use std::fs;

use lh_e2e::{
    fixtures::TestFixture,
    mock_llm::{MockLlmServer, MockTurnReply, request_system_text},
};
use serde_json::{Value, json};

use super::acp_prompt_text;

fn tool_call(call_id: &str, name: &str, args: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: name.to_owned(),
        args,
    }
}

fn text(text: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    }
}

fn assert_continues(earlier: &Value, later: &Value) {
    assert_eq!(earlier["tools"], later["tools"], "the tools changed");
    let earlier_messages = earlier["messages"].as_array().unwrap();
    let later_messages = later["messages"].as_array().unwrap();
    assert!(
        later_messages.starts_with(earlier_messages),
        "the part that was already sent changed\nearlier: {earlier_messages:#?}\nlater: {later_messages:#?}"
    );
}

#[tokio::test]
async fn a_changed_plan_or_memory_leaves_the_sent_part_of_a_conversation_as_it_was() {
    let fixture = TestFixture::new("request-prefix");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![
        tool_call(
            "plan-1",
            "plan",
            json!({ "entries": [{ "content": "PLAN_STEP", "status": "in_progress", "priority": "high" }] }),
        ),
        tool_call(
            "memory-1",
            "memory",
            json!({
                "action": "remember",
                "title": "OWN_MEMORY",
                "type": "decision",
                "hook": "Use e2e tests",
                "body": "Only run core E2E tests.",
                "source": "user"
            }),
        ),
        text("first turn done"),
        text("second turn done"),
        text("third turn done"),
    ]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    acp_prompt_text(&mut client, &session_id, "plan and remember").await;
    acp_prompt_text(&mut client, &session_id, "go on").await;

    let requests = server.captured_json_requests();
    assert_eq!(requests.len(), 4);
    for pair in requests.windows(2) {
        assert_continues(&pair[0], &pair[1]);
    }
    assert!(
        requests[2].to_string().contains("PLAN_STEP")
            && requests[3].to_string().contains("OWN_MEMORY"),
        "the changes are part of the conversation"
    );

    let entries = fs::read_dir(fixture.memory_dir().join("entries")).unwrap();
    let own_entry = entries.into_iter().next().unwrap().unwrap().path();
    let edited = fs::read_to_string(&own_entry)
        .unwrap()
        .replace("OWN_MEMORY", "EDITED_BY_THE_USER");
    fs::write(&own_entry, edited).unwrap();
    acp_prompt_text(&mut client, &session_id, "and now").await;
    let after_edit = server.captured_json_requests().pop().unwrap();
    assert!(
        request_system_text(&after_edit).contains("EDITED_BY_THE_USER"),
        "a memory file that somebody else changed has to reach the model"
    );
}
