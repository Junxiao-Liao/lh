use std::time::Duration;

use lh_e2e::{
    acp_client::AcpClient,
    fixtures::{MockMcpHttpServer, ShellMcpLog, ShellMcpServer, TestFixture},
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

async fn allow_everything_until(client: &mut AcpClient, reached: impl Fn() -> bool) {
    for _ in 0..200 {
        if reached() {
            return;
        }
        let waited = tokio::time::timeout(Duration::from_millis(50), client.read_message()).await;
        if let Ok(message) = waited
            && message["method"] == "session/request_permission"
        {
            let allowed = json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } });
            client
                .send_raw(&json!({ "jsonrpc": "2.0", "id": message["id"], "result": allowed }))
                .await;
        }
    }
    panic!("the session did not get that far");
}

async fn cancel_a_call(
    fixture: &TestFixture,
    call_has_arrived: impl Fn() -> bool,
    server_was_told: impl Fn() -> bool,
) {
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session = client.new_session(&fixture.root).await;
    let text = json!([{ "type": "text", "text": "use the server" }]);
    let prompt = client
        .begin_call(
            "session/prompt",
            json!({ "sessionId": session, "prompt": text }),
        )
        .await;
    allow_everything_until(&mut client, call_has_arrived).await;
    client
        .notify("session/cancel", json!({ "sessionId": session }))
        .await;
    let response = client.wait_for_id(prompt, &mut |_, _| json!({})).await;
    assert_eq!(response["result"]["stopReason"], "cancelled", "{response}");
    allow_everything_until(&mut client, server_was_told).await;
    client.close_session(&session).await;
}

#[tokio::test]
async fn a_cancelled_call_ends_at_once_and_the_server_is_told() {
    let fixture = TestFixture::new("mcp-cancel-stdio");
    let server = MockLlmServer::start(vec![work("call")], "ALLOW");
    fixture.configured_mcp(&server);
    let shell = ShellMcpServer {
        on_call: ":",
        ..ShellMcpServer::default()
    };
    let log = fixture.add_shell_mcp_server("shell", &[], &shell);
    cancel_a_call(
        &fixture,
        || log.count("called") == 1,
        || {
            log.lines().iter().any(|line| {
                line.contains("notifications/cancelled") && line.contains("\"requestId\":3")
            })
        },
    )
    .await;

    let fixture = TestFixture::new("mcp-cancel-http");
    let server = MockLlmServer::start(vec![work("call")], "ALLOW");
    fixture.configured_mcp(&server);
    let remote = MockMcpHttpServer::start(vec![json!({ "name": "work" })]);
    remote.never_answer_calls();
    fixture.add_mcp_server("shell", &["--url", &remote.mcp_url()]);
    cancel_a_call(
        &fixture,
        || remote.tool_call_count() == 1,
        || {
            let calls = remote.recorded_calls();
            let request = calls.iter().find(|call| call["method"] == "tools/call");
            let told = calls
                .iter()
                .find(|call| call["method"] == "notifications/cancelled");
            told.zip(request)
                .is_some_and(|(told, request)| told["params"]["requestId"] == request["id"])
        },
    )
    .await;
}
