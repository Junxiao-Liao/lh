use std::fs;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{
    MockLlmServer, MockTurnReply, captured_json_requests, request_system_text, request_tool_names,
    tool_output,
};
use serde_json::json;

use super::{assert_parent_system_contract, run_tool_calls, subagent_agent_enum};

fn build_memory_workflow_server() -> MockLlmServer {
    MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "m1".to_owned(),
                name: "memory".to_owned(),
                args: json!({
                    "action": "remember",
                    "title": "Build note",
                    "type": "decision",
                    "hook": "Use e2e tests",
                    "body": "Only run core E2E tests in CI.",
                    "source": "user"
                }),
            },
            MockTurnReply::ToolCall {
                call_id: "wf1".to_owned(),
                name: "dynamic_workflow".to_owned(),
                args: json!({
                    "name": "mini-flow",
                    "script": "local r = agent{agent = 'explore', prompt = 'Check workspace', label = 'step1'}; return { summary = r }"
                }),
            },
            MockTurnReply::Text {
                text: "dynamic workflow child ok.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::ToolCall {
                call_id: "general1".to_owned(),
                name: "subagent".to_owned(),
                args: json!({ "agent": "general", "task": "Inspect the workspace", "description": "Verify default general agent" }),
            },
            MockTurnReply::Text {
                text: "Default general child completed.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "Memory and dynamic_workflow completed.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    )
}

#[tokio::test]
async fn acp_core_memory_and_lua_dynamic_workflow_end_to_end() {
    let fixture = TestFixture::new("acp-memory-dynamic-workflow");
    fixture.suppress_official_extensions();
    let server = build_memory_workflow_server();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    assert_eq!(client.initialize_v1().await["result"]["protocolVersion"], 1);
    let session_id = client.new_session(&fixture.root).await;

    let mut approved_permissions = 0usize;
    let prompt_resp = client
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "Record memory and run dynamic_workflow" }] }),
            |method, _| {
                if method == "session/request_permission" {
                    approved_permissions += 1;
                    return json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } });
                }
                json!({})
            },
        )
        .await;
    assert_eq!(prompt_resp["result"]["stopReason"], "end_turn");
    assert!(approved_permissions >= 2);

    let index_path = fixture.memory_dir().join("MEMORY.md");
    assert!(
        index_path.is_file(),
        "expected rebuilt memory at {}",
        index_path.display()
    );
    assert!(
        fs::read_to_string(&index_path)
            .unwrap()
            .contains("Build note")
    );

    let all_requests = server.captured_requests().join("\n");
    assert!(all_requests.contains("dynamic workflow child ok."));
    assert!(all_requests.contains("Default general child completed."));

    let requests = captured_json_requests(&server);
    assert_parent_system_contract(&requests[0]);
    assert_eq!(
        subagent_agent_enum(&requests[0]),
        vec!["explore".to_owned(), "general".to_owned()]
    );
    let general_child = requests
        .iter()
        .find(|r| request_system_text(r).contains("You are general"))
        .unwrap();
    let mut general_tools = request_tool_names(general_child);
    general_tools.sort();
    assert_eq!(
        general_tools,
        vec![
            "bash".to_owned(),
            "edit".to_owned(),
            "memory".to_owned(),
            "read".to_owned(),
            "write".to_owned()
        ]
    );
    let _ = client.child.kill().await;
}

#[test]
fn a_memory_search_lists_every_match_with_the_best_first() {
    let fixture = TestFixture::new("memory-search");
    let entries = fixture.memory_dir().join("entries");
    fs::create_dir_all(&entries).unwrap();
    for number in 1..=30 {
        let title = if number == 30 {
            "Parser rules"
        } else {
            "Other"
        };
        fs::write(
            entries.join(format!("note-{number:02}.md")),
            format!(
                "---\ntitle: {title} {number}\ntype: fact\nhook: note {number}\ncreated: 2026-01-01\nupdated: 2026-01-01\nsource: user\n---\n\nabout the parser\n"
            ),
        )
        .unwrap();
    }
    let run = run_tool_calls(
        &fixture,
        vec![
            (
                "all",
                "memory",
                json!({ "action": "search", "query": "parser" }),
            ),
            (
                "some",
                "memory",
                json!({ "action": "search", "query": "parser", "limit": 5 }),
            ),
        ],
    );
    let all = tool_output(&run.server, "all");
    assert_eq!(all.matches("\n- [").count(), 30, "{all}");
    assert!(all.contains("\n\n- [Parser rules 30]"), "{all}");
    assert!(!all.contains("more match"), "{all}");
    let some = tool_output(&run.server, "some");
    assert_eq!(some.matches("\n- [").count(), 5, "{some}");
    assert!(some.contains("[25 more match]"), "{some}");
}
