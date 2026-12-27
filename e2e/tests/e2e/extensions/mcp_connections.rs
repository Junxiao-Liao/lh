use std::time::Duration;

use lh_e2e::{
    acp_client::AcpClient,
    fixtures::{MockMcpHttpServer, TestFixture},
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

fn tag_tool(name: &str) -> Value {
    json!({
        "name": name,
        "description": "Echo a tag",
        "inputSchema": {
            "type": "object",
            "properties": { "tag": { "type": "string" } },
            "required": ["tag"],
            "additionalProperties": false
        }
    })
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
            .run_lh(&["ext", "config", "mcp", "--set", "idle_timeout_secs=2"])
            .status
            .success()
    );
    fixture.add_mock_stdio_mcp_server("quiet", &["--env", "MOCK_MCP_CALL_SECONDS=4"]);

    let (mut client, session_id) = open_acp_session(&fixture).await;
    let harness = client.child.id().unwrap();
    prompt_allowing_everything(&mut client, &session_id).await;
    assert!(tool_output(&server, "first-call").contains("stdio-mcp-echo-ok"));
    let server_processes = descendant_pids_without_threads(harness);
    assert!(
        !server_processes.is_empty(),
        "a call longer than the idle timeout must not count as idle time"
    );

    wait_for_pids_gone(&server_processes, Duration::from_secs(15));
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
    fixture.add_mock_stdio_mcp_server("brief", &["--idle-timeout", "2"]);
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

    wait_for_pids_gone(&brief_processes, Duration::from_secs(15));
    assert!(
        steady_processes.iter().all(|pid| pid_exists(*pid)),
        "a server without a timeout of its own or of the extension keeps running"
    );
    client.close_session(&session_id).await;
}

#[tokio::test]
async fn changing_a_server_address_replaces_its_catalog_and_connection() {
    let fixture = TestFixture::new("mcp-moved-server");
    let old_home = MockMcpHttpServer::start(vec![tag_tool("old_tool")]);
    let new_home = MockMcpHttpServer::start(vec![tag_tool("new_tool")]);
    let server = MockLlmServer::start(
        vec![
            tool_call(
                "search-before",
                "mcp_search",
                json!({ "server": "moved", "query": "tag" }),
            ),
            done(),
            tool_call(
                "search-after",
                "mcp_search",
                json!({ "server": "moved", "query": "tag" }),
            ),
            tool_call(
                "call-after",
                "mcp_call",
                json!({ "server": "moved", "tool": "new_tool", "arguments": { "tag": "one" } }),
            ),
            done(),
            tool_call(
                "call-with-new-header",
                "mcp_call",
                json!({ "server": "moved", "tool": "new_tool", "arguments": { "tag": "two" } }),
            ),
            done(),
        ],
        "ALLOW",
    );
    fixture.configured_mcp(&server);
    fixture.add_mcp_server("moved", &["--url", &old_home.mcp_url()]);

    let (mut client, session_id) = open_acp_session(&fixture).await;
    prompt_allowing_everything(&mut client, &session_id).await;
    assert!(tool_output(&server, "search-before").contains("old_tool"));

    fixture.add_mcp_server(
        "moved",
        &["--url", &new_home.mcp_url(), "--header", "X-Team=blue"],
    );
    prompt_allowing_everything(&mut client, &session_id).await;
    let found = tool_output(&server, "search-after");
    assert!(
        found.contains("new_tool") && !found.contains("old_tool"),
        "search still shows the previous address: {found}"
    );
    assert!(tool_output(&server, "call-after").contains("mock-mcp:new_tool"));
    assert_eq!(
        (old_home.tool_call_count(), new_home.tool_call_count()),
        (0, 1)
    );
    assert_eq!(
        new_home.received_header_values("x-team").last().unwrap(),
        "blue"
    );

    fixture.add_mcp_server(
        "moved",
        &["--url", &new_home.mcp_url(), "--header", "X-Team=green"],
    );
    prompt_allowing_everything(&mut client, &session_id).await;
    assert!(tool_output(&server, "call-with-new-header").contains("mock-mcp:new_tool"));
    let green_requests = new_home
        .received_header_values("x-team")
        .into_iter()
        .filter(|value| value == "green")
        .count();
    assert!(green_requests > 0, "the open session kept the old header");
    client.close_session(&session_id).await;
}

#[tokio::test]
async fn an_expired_http_session_is_reopened_without_an_error() {
    let fixture = TestFixture::new("mcp-expired-session");
    let remote = MockMcpHttpServer::start(vec![tag_tool("ping")]);
    let ping = |call_id: &str, tag: &str| {
        tool_call(
            call_id,
            "mcp_call",
            json!({ "server": "remote", "tool": "ping", "arguments": { "tag": tag } }),
        )
    };
    let server = MockLlmServer::start(
        vec![
            ping("call-before", "one"),
            done(),
            ping("call-after", "two"),
            done(),
        ],
        "ALLOW",
    );
    fixture.configured_mcp(&server);
    fixture.add_mcp_server("remote", &["--url", &remote.mcp_url()]);

    let (mut client, session_id) = open_acp_session(&fixture).await;
    prompt_allowing_everything(&mut client, &session_id).await;
    assert!(tool_output(&server, "call-before").contains("mock-mcp:ping"));
    remote.forget_sessions();
    prompt_allowing_everything(&mut client, &session_id).await;
    let after = tool_output(&server, "call-after");
    assert!(
        after.contains("mock-mcp:ping") && after.contains("two"),
        "the expired session was not reopened: {after}"
    );
    assert_eq!(remote.call_count("initialize"), 2);
    client.close_session(&session_id).await;
}

#[test]
fn an_event_stream_split_inside_a_character_is_read_completely() {
    let fixture = TestFixture::new("mcp-split-character");
    let remote = MockMcpHttpServer::start(vec![tag_tool("ping")]);
    remote.answer_as_event_stream();
    let tag = "Grüße aus 東京 🚀";
    let server = MockLlmServer::start(
        vec![
            tool_call(
                "call",
                "mcp_call",
                json!({ "server": "remote", "tool": "ping", "arguments": { "tag": tag } }),
            ),
            done(),
        ],
        "ALLOW",
    );
    fixture.configured_mcp(&server);
    fixture.add_mcp_server("remote", &["--url", &remote.mcp_url()]);
    fixture.run_exec(&["--json", "--allow-mutations", "use the server"]);

    let output = tool_output(&server, "call");
    assert!(output.contains(tag), "the answer is damaged: {output}");
}

#[tokio::test]
async fn a_refreshed_search_lists_the_tools_again_over_the_open_connection() {
    let fixture = TestFixture::new("mcp-refreshed-tools");
    let remote = MockMcpHttpServer::start(vec![tag_tool("old_tool")]);
    let search = |call_id: &str, refresh: bool| {
        tool_call(
            call_id,
            "mcp_search",
            json!({ "server": "remote", "query": "tag", "refresh": refresh }),
        )
    };
    let server = MockLlmServer::start(
        vec![
            search("search-before", false),
            done(),
            search("search-refreshed", true),
            tool_call(
                "call-new",
                "mcp_call",
                json!({ "server": "remote", "tool": "new_tool", "arguments": { "tag": "one" } }),
            ),
            done(),
        ],
        "ALLOW",
    );
    fixture.configured_mcp(&server);
    fixture.add_mcp_server("remote", &["--url", &remote.mcp_url()]);

    let (mut client, session_id) = open_acp_session(&fixture).await;
    prompt_allowing_everything(&mut client, &session_id).await;
    assert!(tool_output(&server, "search-before").contains("old_tool"));
    remote.replace_tools(vec![tag_tool("new_tool")]);
    prompt_allowing_everything(&mut client, &session_id).await;
    let refreshed = tool_output(&server, "search-refreshed");
    assert!(
        refreshed.contains("new_tool") && !refreshed.contains("old_tool"),
        "the search still shows the tools from connect time: {refreshed}"
    );
    assert!(tool_output(&server, "call-new").contains("mock-mcp:new_tool"));
    assert_eq!(remote.call_count("initialize"), 1);
    client.close_session(&session_id).await;
}

#[tokio::test]
async fn a_replaced_token_is_used_by_a_session_that_is_already_open() {
    let fixture = TestFixture::new("mcp-replaced-token");
    let private = MockMcpHttpServer::start(vec![tag_tool("ping")]);
    let ping = |call_id: &str| {
        tool_call(
            call_id,
            "mcp_call",
            json!({ "server": "private", "tool": "ping", "arguments": { "tag": "one" } }),
        )
    };
    let server = MockLlmServer::start(
        vec![
            ping("call-before"),
            done(),
            ping("call-refused"),
            done(),
            ping("call-after"),
            done(),
        ],
        "ALLOW",
    );
    fixture.configured_mcp(&server);
    let url = private.mcp_url();
    let header = "Authorization=Bearer {{secret:token}}";
    fixture.add_mcp_server("private", &["--url", &url, "--header", header]);
    let store_token = |token: &str| {
        let arguments = ["ext", "mcp", "secret", "private", "token"];
        let stored = fixture.run_lh_with_input(&arguments, &format!("{token}\n"));
        assert!(stored.status.success());
    };

    store_token("first-token");
    private.check_token_instead_of_session("first-token");
    let (mut client, session_id) = open_acp_session(&fixture).await;
    prompt_allowing_everything(&mut client, &session_id).await;
    assert!(tool_output(&server, "call-before").contains("mock-mcp:ping"));

    private.check_token_instead_of_session("second-token");
    prompt_allowing_everything(&mut client, &session_id).await;
    assert!(tool_output(&server, "call-refused").contains("this token is not valid"));

    store_token("second-token");
    prompt_allowing_everything(&mut client, &session_id).await;
    let after = tool_output(&server, "call-after");
    assert!(
        after.contains("mock-mcp:ping"),
        "the open session kept the old token: {after}"
    );
    client.close_session(&session_id).await;
}

#[test]
fn a_server_with_very_long_descriptions_is_not_asked_again_by_every_session() {
    let fixture = TestFixture::new("mcp-long-descriptions");
    let mut tool = tag_tool("ping");
    tool["description"] = json!("Answer a tag. ".repeat(250_000));
    let remote = MockMcpHttpServer::start(vec![tool]);
    let search = |call_id: &str| tool_call(call_id, "mcp_search", json!({ "query": "calendar" }));
    let turns = vec![search("first"), done(), search("second"), done()];
    let server = MockLlmServer::start(turns, "ALLOW");
    fixture.configured_mcp(&server);
    fixture.add_mcp_server("remote", &["--url", &remote.mcp_url()]);
    for call_id in ["first", "second"] {
        fixture.run_exec(&["--json", "--allow-mutations", "use the server"]);
        let output = tool_output(&server, call_id);
        assert!(output.contains("no matching MCP tools"), "{output}");
    }
    assert_eq!(remote.call_count("tools/list"), 1);
}
