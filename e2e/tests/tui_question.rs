#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

#[path = "tui_question/cancel.rs"]
mod cancel;
#[path = "tui_question/dock.rs"]
mod dock;
#[path = "tui_question/navigation.rs"]
mod navigation;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::pty::Pty;
use serde_json::Value;

pub(crate) fn spawn_with_prompt(fixture: &TestFixture, prompt: &str, cols: u16, rows: u16) -> Pty {
    fixture.spawn_tui_with_args(&[prompt], &[], cols, rows)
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
