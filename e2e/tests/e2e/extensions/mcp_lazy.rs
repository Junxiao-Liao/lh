use lh_e2e::fixtures::{MockMcpHttpServer, TestFixture, write_mock_mcp_stdio_script};
use lh_e2e::mock_llm::{
    MockLlmServer, MockTurnReply, request_system_text, request_tool_names, tool_output,
};
use serde_json::json;

#[test]
fn mcp_reaches_the_model_only_while_a_server_is_enabled() {
    let fixture = TestFixture::new("no-servers");
    fixture.suppress_official_extensions();
    assert!(
        fixture
            .run_lh(&["install", "official:mcp"])
            .status
            .success()
    );
    let text_turn = |text: &str| MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    };
    let server = MockLlmServer::start(
        vec![
            text_turn("nothing configured"),
            text_turn("server disabled"),
            text_turn("server enabled"),
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");

    fixture.run_exec(&["--json", "first question"]);
    let add = fixture.run_lh(&[
        "ext",
        "mcp",
        "add",
        "offline",
        "--url",
        "http://127.0.0.1:9/mcp",
        "--disabled",
    ]);
    assert!(
        add.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&add.stderr)
    );
    fixture.run_exec(&["--json", "second question"]);
    assert!(
        fixture
            .run_lh(&["ext", "mcp", "enable", "offline"])
            .status
            .success()
    );
    fixture.run_exec(&["--json", "third question"]);

    let requests = server.captured_json_requests();
    assert_eq!(requests.len(), 3);
    for request in &requests[..2] {
        assert!(
            !request.to_string().to_ascii_lowercase().contains("mcp"),
            "a request without an enabled server mentions MCP: {request}"
        );
    }
    let tools = request_tool_names(&requests[2]);
    for expected in ["mcp_search", "mcp_call", "mcp_run"] {
        assert!(
            tools.iter().any(|tool| tool == expected),
            "missing {expected}: {tools:?}"
        );
    }
    let system = request_system_text(&requests[2]);
    assert!(
        system.contains("MCP tools (") && system.contains("- offline (not yet indexed)"),
        "missing MCP catalog: {system}"
    );
}

fn register_mock_mcp_servers(fixture: &TestFixture) -> MockMcpHttpServer {
    let mcp_http = MockMcpHttpServer::start(vec![json!({
        "name": "math_add",
        "description": "Add two integers",
        "inputSchema": {
            "type": "object",
            "properties": { "a": { "type": "integer" }, "b": { "type": "integer" } },
            "required": ["a", "b"],
            "additionalProperties": false
        }
    })]);
    let add_http = fixture.run_lh(&[
        "ext",
        "mcp",
        "add",
        "httpdemo",
        "--url",
        &mcp_http.mcp_url(),
    ]);
    assert!(
        add_http.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&add_http.stderr)
    );

    let (stdio_cmd, stdio_args, _script) = write_mock_mcp_stdio_script(&fixture.base.join("stdio"));
    let mut add_stdio_args = vec![
        "ext",
        "mcp",
        "add",
        "stdiodemo",
        "--transport",
        "stdio",
        "--",
        stdio_cmd.as_str(),
    ];
    for arg in &stdio_args {
        add_stdio_args.push(arg.as_str());
    }
    let add_stdio = fixture.run_lh(&add_stdio_args);
    assert!(
        add_stdio.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&add_stdio.stderr)
    );
    mcp_http
}

fn build_mcp_lazy_server() -> MockLlmServer {
    MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "search-http".to_owned(),
                name: "mcp_search".to_owned(),
                args: json!({ "server": "httpdemo", "query": "math", "refresh": true }),
            },
            MockTurnReply::ToolCall {
                call_id: "call-denied".to_owned(),
                name: "mcp_call".to_owned(),
                args: json!({ "server": "httpdemo", "tool": "math_add", "arguments": { "a": 2, "b": 3 } }),
            },
            MockTurnReply::ToolCall {
                call_id: "call-allowed".to_owned(),
                name: "mcp_call".to_owned(),
                args: json!({ "server": "stdiodemo", "tool": "stdio_echo", "arguments": { "text": "hello" } }),
            },
            MockTurnReply::Text {
                text: "mcp lazy done".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    )
}

#[tokio::test]
async fn mcp_http_and_stdio_lazy_load_search_and_gate_approval() {
    let fixture = TestFixture::new("mcp-lazy-http-stdio");
    fixture.suppress_official_extensions();
    assert!(
        fixture
            .run_lh(&["install", "official:mcp"])
            .status
            .success()
    );
    let mcp_http = register_mock_mcp_servers(&fixture);
    let server = build_mcp_lazy_server();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    let mut prompts_seen = 0usize;
    let resp = client
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "exercise mcp lazy loading" }] }),
            |method, params| {
                if method == "session/request_permission" {
                    prompts_seen += 1;
                    let raw = params.to_string();
                    if raw.contains("math_add") {
                        return json!({ "outcome": { "outcome": "selected", "optionId": "reject_once" } });
                    }
                    return json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } });
                }
                json!({})
            },
        )
        .await;
    assert_eq!(resp["result"]["stopReason"], "end_turn");
    assert!(
        prompts_seen >= 2,
        "expected approval gates for both MCP calls, got {prompts_seen}"
    );
    let search_out = tool_output(&server, "search-http");
    assert!(search_out.contains("math_add") && search_out.contains("additionalProperties"));
    let denied_out = tool_output(&server, "call-denied");
    assert!(denied_out.contains("denied") || denied_out.contains("rejected"));
    assert_eq!(mcp_http.tool_call_count(), 0);
    let allowed_out = tool_output(&server, "call-allowed");
    assert!(
        allowed_out.contains("stdio-mcp-echo-ok"),
        "allowed stdio out: {allowed_out}"
    );
    let _ = client.child.kill().await;
}
