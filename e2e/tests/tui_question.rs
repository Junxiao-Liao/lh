#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

#[path = "tui_question/approval_content.rs"]
mod approval_content;
#[path = "tui_question/approval_exact_command.rs"]
mod approval_exact_command;
#[path = "tui_question/approval_reviewer.rs"]
mod approval_reviewer;
#[path = "tui_question/approval_typing.rs"]
mod approval_typing;
#[path = "tui_question/cancel.rs"]
mod cancel;
#[path = "tui_question/dock.rs"]
mod dock;
#[path = "tui_question/navigation.rs"]
mod navigation;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::Pty;
use serde_json::Value;

pub(crate) fn spawn_with_prompt(fixture: &TestFixture, prompt: &str, cols: u16, rows: u16) -> Pty {
    fixture.spawn_tui_with_args(&[prompt], &[], cols, rows)
}

pub(crate) fn spawn_asking(
    fixture: &TestFixture,
    server: &MockLlmServer,
    approval_mode: &str,
    (cols, rows): (u16, u16),
) -> Pty {
    fixture.configured_mock_server(&server.base_url());
    fixture.configure_key("approval.mode", approval_mode);
    fixture.spawn_tui_with_args(&[], &[], cols, rows)
}

pub(crate) fn tool_call(call_id: &str, name: &str, args: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: name.to_owned(),
        args,
    }
}

pub(crate) fn final_text(text: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    }
}

pub(crate) fn tool_messages(request: &Value) -> Vec<(String, String)> {
    request["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|message| message["role"] == "tool")
        .map(|message| {
            (
                message["tool_call_id"].as_str().unwrap_or("").to_owned(),
                message["content"].as_str().unwrap_or("").to_owned(),
            )
        })
        .collect()
}
