use lh_e2e::{
    fixtures::TestFixture,
    mock_llm::{MockLlmServer, MockTurnReply, request_system_text},
};
use regex::Regex;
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

fn current_date_line(request: &Value) -> String {
    let system = request_system_text(request);
    let pattern = Regex::new(r"(?m)^Current date: \d{4}-\d{2}-\d{2}$").unwrap();
    pattern
        .find(&system)
        .unwrap_or_else(|| panic!("missing current date in system prompt:\n{system}"))
        .as_str()
        .to_owned()
}

fn assert_continues(earlier: &Value, later: &Value) {
    assert_eq!(earlier["tools"], later["tools"], "the tools changed");
    assert_eq!(
        request_system_text(earlier),
        request_system_text(later),
        "the system prefix changed"
    );
    let earlier_messages = earlier["messages"].as_array().unwrap();
    let later_messages = later["messages"].as_array().unwrap();
    assert!(
        later_messages.starts_with(earlier_messages),
        "the part that was already sent changed\nearlier: {earlier_messages:#?}\nlater: {later_messages:#?}"
    );
}

#[tokio::test]
async fn a_changed_plan_leaves_the_sent_part_of_a_conversation_as_it_was() {
    let fixture = TestFixture::new("request-prefix");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![
        tool_call(
            "plan-1",
            "plan",
            json!({ "entries": [{ "content": "PLAN_STEP", "status": "in_progress", "priority": "high" }] }),
        ),
        text("first turn done"),
        text("second turn done"),
    ]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    acp_prompt_text(&mut client, &session_id, "plan").await;
    acp_prompt_text(&mut client, &session_id, "go on").await;

    let requests = server.captured_json_requests();
    assert_eq!(requests.len(), 3);
    let date_line = current_date_line(&requests[0]);
    for request in &requests[1..] {
        assert_eq!(current_date_line(request), date_line);
    }
    for pair in requests.windows(2) {
        assert_continues(&pair[0], &pair[1]);
    }
    assert!(
        requests[2].to_string().contains("PLAN_STEP"),
        "the change is part of the conversation"
    );
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn parent_and_child_requests_include_the_current_date_in_the_system_prefix() {
    let fixture = TestFixture::new("request-date-child");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![
        tool_call(
            "child-1",
            "subagent",
            json!({ "agent": "explore", "task": "Inspect the project", "description": "Check date" }),
        ),
        text("child done"),
        text("parent done"),
    ]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    acp_prompt_text(&mut client, &session_id, "check with child").await;

    let requests = server.captured_json_requests();
    assert_eq!(requests.len(), 3, "{requests:#?}");
    let date_line = current_date_line(&requests[0]);
    assert_eq!(current_date_line(&requests[1]), date_line);
    assert_eq!(current_date_line(&requests[2]), date_line);
    assert_continues(&requests[0], &requests[2]);
    let _ = client.child.kill().await;
}
