use lh_e2e::fixtures::{MockMcpHttpServer, TestFixture};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::json;

#[test]
fn mcp_run_lua_sandbox_batches_calls_and_enforces_limits() {
    let fixture = TestFixture::new("mcp-lua-sandbox");
    fixture.suppress_official_extensions();
    assert!(
        fixture
            .run_lh(&["install", "official:mcp"])
            .status
            .success()
    );
    let mcp_http = MockMcpHttpServer::start(vec![json!({
        "name": "ping",
        "description": "Echo a tag",
        "inputSchema": {
            "type": "object",
            "properties": { "tag": { "type": "string" } },
            "required": ["tag"],
            "additionalProperties": false
        }
    })]);
    assert!(
        fixture
            .run_lh(&["ext", "mcp", "add", "batch", "--url", &mcp_http.mcp_url()])
            .status
            .success()
    );

    let batch_script = "local a = mcp.call('batch', 'ping', { tag = 'one' }); local b = mcp.call('batch', 'ping', { tag = 'two' }); return { first = a, second = b }";
    let escape_script = "return { has_os = (os ~= nil), has_io = (io ~= nil) }";
    let memory_script = "local s = 'x'; while true do s = s .. s end";
    let budget_script = "local s = 0; while true do s = s + 1 end";
    let many_calls_script = "for i = 1, 40 do mcp.call('batch', 'ping', { tag = tostring(i) }) end; return 'forty calls'";

    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "lua-batch".to_owned(),
                name: "mcp_run".to_owned(),
                args: json!({ "script": batch_script }),
            },
            MockTurnReply::ToolCall {
                call_id: "lua-escape".to_owned(),
                name: "mcp_run".to_owned(),
                args: json!({ "script": escape_script }),
            },
            MockTurnReply::ToolCall {
                call_id: "lua-mem".to_owned(),
                name: "mcp_run".to_owned(),
                args: json!({ "script": memory_script }),
            },
            MockTurnReply::ToolCall {
                call_id: "lua-budget".to_owned(),
                name: "mcp_run".to_owned(),
                args: json!({ "script": budget_script }),
            },
            MockTurnReply::ToolCall {
                call_id: "lua-many-calls".to_owned(),
                name: "mcp_run".to_owned(),
                args: json!({ "script": many_calls_script, "timeout_ms": 100 }),
            },
            MockTurnReply::Text {
                text: "lua sandbox complete".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&["--json", "--allow-mutations", "exercise mcp_run sandbox"]);

    let batch_out = tool_output(&server, "lua-batch");
    assert!(
        batch_out.contains("mock-mcp:ping")
            && batch_out.contains("one")
            && batch_out.contains("two")
    );
    let escape_out = tool_output(&server, "lua-escape");
    assert!(
        escape_out.contains("\"has_os\":false") && escape_out.contains("\"has_io\":false"),
        "escape: {escape_out}"
    );
    let mem_out = tool_output(&server, "lua-mem");
    assert!(mem_out.contains("ran out of memory"), "mem: {mem_out}");
    let budget_out = tool_output(&server, "lua-budget");
    assert!(
        budget_out.contains("mcp_run stopped (step limit)"),
        "budget: {budget_out}"
    );
    let many_calls_out = tool_output(&server, "lua-many-calls");
    assert!(
        many_calls_out.contains("forty calls"),
        "many calls: {many_calls_out}"
    );
}
