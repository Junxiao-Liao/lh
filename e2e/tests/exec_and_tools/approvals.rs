use std::{fs, process::Stdio};

use lh_e2e::fixtures::{TestFixture, query_strings};
use lh_e2e::mock_llm::{
    MockLlmServer, MockTurnReply, captured_json_requests, request_system_text, request_tool_names,
};
use serde_json::{Value, json};

use super::{assert_parent_system_contract, subagent_agent_enum};

fn build_core_tools_server() -> MockLlmServer {
    MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "r1".to_owned(),
                name: "read".to_owned(),
                args: json!({ "path": "read-note.txt" }),
            },
            MockTurnReply::ToolCall {
                call_id: "e1".to_owned(),
                name: "edit".to_owned(),
                args: json!({ "files": [{ "path": "hello.txt", "edits": [{ "old_text": "before line", "new_text": "after line" }] }] }),
            },
            MockTurnReply::ToolCall {
                call_id: "b1".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": "echo hello-from-bash" }),
            },
            MockTurnReply::ToolCall {
                call_id: "s1".to_owned(),
                name: "skill".to_owned(),
                args: json!({}),
            },
            MockTurnReply::ToolCall {
                call_id: "skill-load".to_owned(),
                name: "skill".to_owned(),
                args: json!({ "name": "round-five-nested" }),
            },
            MockTurnReply::ToolCall {
                call_id: "x1".to_owned(),
                name: "echo_tag".to_owned(),
                args: json!({ "tag": "e2e" }),
            },
            MockTurnReply::ToolCall {
                call_id: "sub1".to_owned(),
                name: "subagent".to_owned(),
                args: json!({ "agent": "explore", "task": "Inspect hello.txt", "description": "Inspect file" }),
            },
            MockTurnReply::Text {
                text: "Child found after line.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "All core exec tools succeeded.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    )
}

fn assert_core_tools_requests_and_audit(
    fixture: &TestFixture,
    server: &MockLlmServer,
    session_id: &str,
) {
    let all_requests = server.captured_requests().join("\n");
    for needle in [
        "read-only content reached the model",
        "hello-from-bash",
        "extension-authoring",
        "ROUND_FIVE_NESTED_BODY marker.",
        "lua-tag:e2e",
        "Child found after line.",
    ] {
        assert!(all_requests.contains(needle), "missing {needle}");
    }
    let requests = captured_json_requests(server);
    assert_parent_system_contract(&requests[0]);
    assert_eq!(
        subagent_agent_enum(&requests[0]),
        vec!["explore".to_owned(), "general".to_owned()]
    );
    let explore_child = requests
        .iter()
        .find(|r| request_system_text(r).contains("You are explore"))
        .unwrap();
    let mut explore_tools = request_tool_names(explore_child);
    explore_tools.sort();
    assert_eq!(
        explore_tools,
        vec!["bash".to_owned(), "memory".to_owned(), "read".to_owned()]
    );

    assert!(
        fixture
            .session_dir(session_id)
            .join("debug.jsonl")
            .is_file()
    );
    let rt = tokio::runtime::Runtime::new().unwrap();
    let audits = rt.block_on(query_strings(
        &fixture.sessions_dir().join(format!("{session_id}.db")),
        "SELECT action_kind || '|' || outcome || '|' || verdict || '|' || resource FROM approval_decision WHERE resource LIKE '%read-note.txt'",
    ));
    assert!(
        audits
            .iter()
            .any(|row| row.starts_with("path-read|allowed|static_allow|")),
        "audits: {audits:?}"
    );
}

#[test]
fn exec_core_tools_edit_bash_skill_subagent_extension_and_debug_log() {
    let fixture = TestFixture::new("exec-tools");
    fixture.suppress_official_extensions();
    fs::write(fixture.root.join("hello.txt"), "before line\n").unwrap();
    fs::write(
        fixture.root.join("read-note.txt"),
        "read-only content reached the model\n",
    )
    .unwrap();
    let skill_dir = fixture.root.join(".agents/skills/round-five-nested");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: round-five-nested\ndescription: A nested fixture\n---\n\nROUND_FIVE_NESTED_BODY marker.\n",
    )
    .unwrap();
    let nested = fixture.root.join("a/b");
    fs::create_dir_all(&nested).unwrap();

    let server = build_core_tools_server();
    let ext_src = fixture.write_extension(
        "mock-core-ext",
        &format!("name = \"mockcore\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n\n[provider]\nid = \"mock\"\nbase_url = \"{}\"\nformat = \"chat-completions\"\n[provider.auth]\nkind = \"none\"\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n", server.base_url()),
        "register_tool(\"echo_tag\", \"Echo tag\", { type = \"object\", properties = { tag = { type = \"string\" } }, required = { \"tag\" } }, function(args) return \"lua-tag:\" .. tostring(args.tag or \"\") end)\n",
    );
    fixture.install_extension(&ext_src, Some("mockcore"));
    fixture.configure_model_blocking("mock/m1");

    let output = fixture
        .command(&["exec", "--json", "--allow-mutations", "Run core tools"])
        .current_dir(&nested)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(parsed["final_text"], "All core exec tools succeeded.");
    assert_eq!(
        fs::read_to_string(fixture.root.join("hello.txt")).unwrap(),
        "after line\n"
    );

    let session_id = parsed["session_id"].as_str().unwrap();
    assert_core_tools_requests_and_audit(&fixture, &server, session_id);
}

#[test]
fn exec_subagent_schema_omits_disabled_general_agent() {
    let fixture = TestFixture::new("exec-disabled-general");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "schema inspected".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_key("subagents.general.enabled", "false");
    fixture.run_exec(&["--json", "Inspect schema"]);
    let first = captured_json_requests(&server).into_iter().next().unwrap();
    assert_parent_system_contract(&first);
    assert_eq!(subagent_agent_enum(&first), vec!["explore".to_owned()]);
}

#[test]
fn exec_delegation_tools_reject_unknown_keys() {
    let fixture = TestFixture::new("delegation-unknown-keys");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "dk1".to_owned(),
                name: "subagent".to_owned(),
                args: json!({ "task": "inspect", "bogus": 1 }),
            },
            MockTurnReply::ToolCall {
                call_id: "dk2".to_owned(),
                name: "deep_research".to_owned(),
                args: json!({ "action": "list", "bogus": 1 }),
            },
            MockTurnReply::ToolCall {
                call_id: "dk3".to_owned(),
                name: "dynamic_workflow".to_owned(),
                args: json!({ "script": "return {}", "bogus": 1 }),
            },
            MockTurnReply::Text {
                text: "delegation keys done".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&[
        "--json",
        "--allow-mutations",
        "Check delegation strict keys",
    ]);
    let all_requests = server.captured_requests().join("\n");
    assert!(
        all_requests.contains("unknown argument(s) for subagent: bogus; valid arguments are: action, agent, background, child_id, description, model, task"),
        "subagent unknown-key rejection: {all_requests}"
    );
    assert!(
        all_requests.contains("unknown argument(s) for deep_research: bogus; valid arguments are: action, context, depth, fetch_tools, parallel, passage_id, question, resume, run_id, search_tools, token_budget"),
        "deep_research unknown-key rejection: {all_requests}"
    );
    assert!(
        all_requests.contains("unknown argument(s) for dynamic_workflow: bogus; valid arguments are: arguments, budget_tokens, name, resume, script"),
        "dynamic_workflow unknown-key rejection: {all_requests}"
    );
}
