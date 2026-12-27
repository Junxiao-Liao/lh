#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "goal/acp_commands.rs"]
mod acp_commands;
#[path = "goal/endings.rs"]
mod endings;
#[path = "goal/pausing.rs"]
mod pausing;

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{Pty, wait_for};
use serde_json::{Value, json};

pub(crate) fn text(reply: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: reply.to_owned(),
        delay_ms: 0,
    }
}

pub(crate) fn read_notes(call_id: &str) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: "read".to_owned(),
        args: json!({ "path": "notes.txt" }),
    }
}

pub(crate) fn update_goal(status: &str, note: &str) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: format!("goal-{status}"),
        name: "update_goal".to_owned(),
        args: json!({ "status": status, "progress_note": note }),
    }
}

pub(crate) fn fixture_with(tag: &str, server: &MockLlmServer) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_scoped_value("approval.mode", "yolo", WriteScope::Project);
    std::fs::write(fixture.root.join("notes.txt"), "a note\n").unwrap();
    fixture
}

pub(crate) fn open(fixture: &TestFixture) -> Pty {
    let mut pty = fixture.spawn_tui(120, 36);
    wait_for(&mut pty, "Quick Start");
    pty
}

pub(crate) fn stored_status(fixture: &TestFixture) -> Vec<String> {
    let session = fixture.session_ids().into_iter().next().unwrap();
    let database = fixture.sessions_dir().join(format!("{session}.db"));
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(query_strings(&database, "SELECT status FROM session_goal"))
}

pub(crate) fn last_message(request: &Value) -> String {
    request["messages"]
        .as_array()
        .and_then(|messages| messages.last())
        .map_or_default(Value::to_string)
}
