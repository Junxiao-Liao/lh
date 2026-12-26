#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "tui_conversation/answer_layout.rs"]
mod answer_layout;
#[path = "tui_conversation/compaction.rs"]
mod compaction;
#[path = "tui_conversation/context_size.rs"]
mod context_size;
#[path = "tui_conversation/cut_answers.rs"]
mod cut_answers;
#[path = "tui_conversation/leaving_running_work.rs"]
mod leaving_running_work;
#[path = "tui_conversation/long_turns.rs"]
mod long_turns;
#[path = "tui_conversation/masked_rows.rs"]
mod masked_rows;
#[path = "tui_conversation/queued_prompts.rs"]
mod queued_prompts;
#[path = "tui_conversation/read_only.rs"]
mod read_only;
#[path = "tui_conversation/reopening.rs"]
mod reopening;
#[path = "tui_conversation/reports.rs"]
mod reports;
#[path = "tui_conversation/session_list.rs"]
mod session_list;
#[path = "tui_conversation/side_question.rs"]
mod side_question;
#[path = "tui_conversation/tool_rows.rs"]
mod tool_rows;
#[path = "tui_conversation/tree_rows.rs"]
mod tree_rows;
#[path = "tui_conversation/unfinished_turns.rs"]
mod unfinished_turns;
#[path = "tui_conversation/unreadable_sessions.rs"]
mod unreadable_sessions;
#[path = "tui_conversation/unsent_text.rs"]
mod unsent_text;

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::pty::{Pty, wait_for, wait_for_screen};
use serde_json::Value;

pub(crate) fn tool_call(call_id: &str, name: &str, args: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: name.to_owned(),
        args,
    }
}

pub(crate) fn text(reply: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: reply.to_owned(),
        delay_ms: 0,
    }
}

pub(crate) fn fixture_with(tag: &str, server: &MockLlmServer) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_scoped_value("approval.mode", "yolo", WriteScope::Project);
    fixture
}

pub(crate) fn open(fixture: &TestFixture, cols: u16, rows: u16) -> Pty {
    let mut pty = fixture.spawn_tui(cols, rows);
    wait_for(&mut pty, "Quick Start");
    pty
}

pub(crate) fn wait_for_end_of_turn(pty: &mut Pty, reply: &str) -> String {
    wait_for_screen(
        pty,
        |screen| screen.contains(reply) && !screen.contains("running"),
        &format!("the turn ends with {reply}"),
    )
}

pub(crate) fn main_session_id(fixture: &TestFixture) -> String {
    fixture
        .session_ids()
        .into_iter()
        .find(|id| !id.starts_with("c-"))
        .unwrap()
}

pub(crate) fn reopen(fixture: &TestFixture, cols: u16, rows: u16) -> Pty {
    let session = main_session_id(fixture);
    fixture.spawn_tui_with_args(&["resume", &session], &[], cols, rows)
}
