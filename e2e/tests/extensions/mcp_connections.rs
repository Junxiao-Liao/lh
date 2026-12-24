use std::time::Duration;

use lh_e2e::{
    acp_client::AcpClient,
    fixtures::TestFixture,
    mock_llm::{MockLlmServer, MockTurnReply, tool_output},
    process::{descendant_pids_without_threads, pid_exists, wait_for_pids_gone},
};
use serde_json::{Value, json};

fn tool_call(call_id: &str, name: &str, args: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: name.to_owned(),
        args,
    }
}

fn done() -> MockTurnReply {
    MockTurnReply::Text {
        text: "done".to_owned(),
        delay_ms: 0,
    }
}

fn echo_call(call_id: &str, server: &str) -> MockTurnReply {
    tool_call(
        call_id,
        "mcp_call",
        json!({ "server": server, "tool": "stdio_echo", "arguments": { "text": "hello" } }),
    )
}

async fn open_acp_session(fixture: &TestFixture) -> (AcpClient, String) {
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    (client, session_id)
}

async fn prompt_allowing_everything(client: &mut AcpClient, session_id: &str) {
    let response = client
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "use the server" }] }),
            |_, _| json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } }),
        )
        .await;
    assert_eq!(response["result"]["stopReason"], "end_turn", "{response}");
}

#[tokio::test]
async fn stdio_server_survives_a_long_call_and_exits_once_idle() {
    let fixture = TestFixture::new("mcp-idle-exit");
    let server = MockLlmServer::start(vec![echo_call("first-call", "quiet"), done()], "ALLOW");
    fixture.configured_mcp(&server);
    assert!(
        fixture
            .run_lh(&["ext", "config", "mcp", "--set", "idle_timeout_secs=10"])
            .status
            .success()
    );
    fixture.add_mock_stdio_mcp_server("quiet", &["--env", "MOCK_MCP_CALL_SECONDS=12"]);

    let (mut client, session_id) = open_acp_session(&fixture).await;
    let harness = client.child.id().unwrap();
    prompt_allowing_everything(&mut client, &session_id).await;
    assert!(tool_output(&server, "first-call").contains("stdio-mcp-echo-ok"));
    let server_processes = descendant_pids_without_threads(harness);
    assert!(
        !server_processes.is_empty(),
        "a call longer than the idle timeout must not count as idle time"
    );

    wait_for_pids_gone(&server_processes, Duration::from_secs(25));
    assert!(pid_exists(harness));
    client.close_session(&session_id).await;
}

#[tokio::test]
async fn idle_timeout_flag_decides_when_its_own_server_closes() {
    let fixture = TestFixture::new("mcp-idle-flag");
    let server = MockLlmServer::start(
        vec![
            echo_call("brief-call", "brief"),
            done(),
            echo_call("steady-call", "steady"),
            done(),
        ],
        "ALLOW",
    );
    fixture.configured_mcp(&server);
    fixture.add_mock_stdio_mcp_server("brief", &["--idle-timeout", "10"]);
    fixture.add_mock_stdio_mcp_server("steady", &[]);

    let (mut client, session_id) = open_acp_session(&fixture).await;
    let harness = client.child.id().unwrap();
    prompt_allowing_everything(&mut client, &session_id).await;
    let brief_processes = descendant_pids_without_threads(harness);
    assert!(!brief_processes.is_empty(), "the brief server should run");
    prompt_allowing_everything(&mut client, &session_id).await;
    let steady_processes: Vec<u32> = descendant_pids_without_threads(harness)
        .into_iter()
        .filter(|pid| !brief_processes.contains(pid))
        .collect();
    assert!(!steady_processes.is_empty(), "the steady server should run");

    wait_for_pids_gone(&brief_processes, Duration::from_secs(25));
    assert!(
        steady_processes.iter().all(|pid| pid_exists(*pid)),
        "a server without its own timeout keeps the extension default"
    );
    client.close_session(&session_id).await;
}
