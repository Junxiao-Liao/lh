#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "exec_and_tools/approvals.rs"]
mod approvals;
#[path = "exec_and_tools/exec.rs"]
mod exec;
#[path = "exec_and_tools/full_output_path.rs"]
mod full_output_path;
#[path = "exec_and_tools/image_read.rs"]
mod image_read;
#[path = "exec_and_tools/long_files.rs"]
mod long_files;
#[path = "exec_and_tools/memory.rs"]
mod memory;
#[path = "exec_and_tools/project_limits.rs"]
mod project_limits;
#[path = "exec_and_tools/protocols.rs"]
mod protocols;
#[path = "exec_and_tools/provider_replies.rs"]
mod provider_replies;
#[path = "exec_and_tools/reasoning.rs"]
mod reasoning;
#[cfg(feature = "bundled")]
#[path = "exec_and_tools/sandbox_state.rs"]
mod sandbox_state;
#[path = "exec_and_tools/tools.rs"]
mod tools;

use std::{fs, process::Output};

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

pub(crate) struct ToolRun {
    pub(crate) server: MockLlmServer,
    pub(crate) output: Output,
}

pub(crate) fn run_tool_calls(fixture: &TestFixture, calls: Vec<(&str, &str, Value)>) -> ToolRun {
    let run = run_tool_calls_of_any_outcome(fixture, calls);
    assert!(run.output.status.success(), "{:?}", run.output);
    run
}

pub(crate) fn run_tool_calls_of_any_outcome(
    fixture: &TestFixture,
    calls: Vec<(&str, &str, Value)>,
) -> ToolRun {
    fixture.suppress_official_extensions();
    let mut turns = calls
        .into_iter()
        .map(|(call_id, name, args)| MockTurnReply::ToolCall {
            call_id: call_id.to_owned(),
            name: name.to_owned(),
            args,
        })
        .collect::<Vec<_>>();
    turns.push(MockTurnReply::Text {
        text: "tool contract complete".to_owned(),
        delay_ms: 0,
    });
    let server = MockLlmServer::start(turns, "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let output = fixture.run_lh(&[
        "exec",
        "--json",
        "--allow-mutations",
        "exercise the requested tools",
    ]);
    ToolRun { server, output }
}

pub(crate) fn run_single_tool(fixture: &TestFixture, name: &str, args: Value) -> ToolRun {
    run_tool_calls(fixture, vec![("contract_call", name, args)])
}

pub(crate) fn session_id(output: &Output) -> String {
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

pub(crate) fn debug_tool_event(fixture: &TestFixture, output: &Output, call_id: &str) -> Value {
    let path = fixture.session_dir(&session_id(output)).join("debug.jsonl");
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
    text.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .rev()
        .find(|event| event["kind"] == "tool_completed" && event["call_id"] == call_id)
        .unwrap_or_else(|| panic!("missing debug completion for {call_id}: {text}"))
}

pub(crate) fn exact_edit(path: &str, old_text: &str, new_text: &str) -> Value {
    json!({
        "files": [{
            "path": path,
            "edits": [{ "old_text": old_text, "new_text": new_text }]
        }]
    })
}

pub(crate) fn assert_rejected_without_effect(fixture: &TestFixture, run: &ToolRun, call_id: &str) {
    let event = debug_tool_event(fixture, &run.output, call_id);
    assert_eq!(event["outcome"], "rejected", "debug event: {event}");
    assert_eq!(event["effect_outcome"], "none", "debug event: {event}");
}

pub(crate) fn assert_parent_system_contract(request: &Value) {
    let system = lh_e2e::mock_llm::request_system_text(request);
    for forbidden in [
        "Available native lh subagents",
        "agent catalog",
        "model:",
        "/config",
        "enabled by default",
        "accessed via an API",
        "think step-by-step",
        "System reminders",
    ] {
        assert!(
            !system.contains(forbidden),
            "parent system must not contain {forbidden:?}: {system}"
        );
    }
}

pub(crate) fn subagent_agent_enum(request: &Value) -> Vec<String> {
    request["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool.pointer("/function/name").and_then(Value::as_str) == Some("subagent"))
        .and_then(|tool| tool.pointer("/function/parameters/properties/agent/enum"))
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

pub(crate) fn install_auth_provider(
    fixture: &TestFixture,
    base_url: &str,
    auth_toml: &str,
    wire_format: &str,
) {
    let ext_toml = format!(
        "name = \"mockprov\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n\n[provider]\nid = \"mock\"\nbase_url = \"{base_url}\"\nformat = \"{wire_format}\"\n{auth_toml}\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\nthinking_levels = [\"low\", \"medium\", \"high\"]\nthinking_style = \"effort\"\n[[provider.models]]\nid = \"m2\"\ncontext_window = 32768\ninput_image = false\n"
    );
    let source = fixture.write_extension("mock-provider-ext", &ext_toml, "");
    fixture.install_extension(&source, Some("mockprov"));
}
