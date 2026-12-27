mod answer_layout;
mod compaction;
mod context_size;
mod cut_answers;
mod leaving_running_work;
mod long_turns;
mod masked_rows;
mod queued_prompts;
mod read_only;
mod reopening;
mod reports;
mod session_list;
mod side_question;
mod tool_rows;
mod tree_rows;
mod unfinished_turns;
mod unreadable_sessions;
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
