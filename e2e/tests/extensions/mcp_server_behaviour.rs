use lh_e2e::{
    fixtures::{ShellMcpLog, ShellMcpServer, TestFixture},
    mock_llm::{MockLlmServer, MockTurnReply, tool_output},
};
use serde_json::{Value, json};

fn tool_call(call_id: &str, name: &str, args: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: name.to_owned(),
        args,
    }
}

fn work(call_id: &str) -> MockTurnReply {
    tool_call(
        call_id,
        "mcp_call",
        json!({ "server": "shell", "tool": "work", "arguments": {} }),
    )
}

fn done() -> MockTurnReply {
    MockTurnReply::Text {
        text: "done".to_owned(),
        delay_ms: 0,
    }
}

fn run_with_shell_server(
    fixture: &TestFixture,
    shell: &ShellMcpServer<'_>,
    turns: Vec<MockTurnReply>,
) -> (ShellMcpLog, MockLlmServer) {
    let server = MockLlmServer::start(turns.into_iter().chain([done()]).collect(), "ALLOW");
    fixture.configured_mcp(&server);
    let log = fixture.add_shell_mcp_server("shell", &[], shell);
    fixture.run_exec(&["--json", "--allow-mutations", "use the server"]);
    (log, server)
}

#[test]
fn a_server_that_asks_before_it_answers_gets_its_replies() {
    let fixture = TestFixture::new("mcp-server-asks");
    let (log, server) = run_with_shell_server(
        &fixture,
        &ShellMcpServer {
            on_call: r#"
      printf '{"jsonrpc":"2.0","id":"alive","method":"ping"}\n'
      IFS= read -r reply; printf '%s\n' "$reply" >> "$log"
      printf '{"jsonrpc":"2.0","id":%s,"method":"roots/list"}\n' "$id"
      IFS= read -r reply; printf '%s\n' "$reply" >> "$log"
      answer 'work finished'"#,
            ..ShellMcpServer::default()
        },
        vec![work("call")],
    );
    let output = tool_output(&server, "call");
    assert!(output.contains("work finished"), "{output}");
    let replies: Vec<Value> = log
        .lines()
        .iter()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|message| message.get("method").is_none())
        .collect();
    assert_eq!(replies.len(), 2, "{replies:?}");
    assert_eq!(replies[0]["id"], "alive");
    assert_eq!(replies[0]["result"], json!({}));
    assert_eq!(replies[1]["error"]["code"], -32601);
}
