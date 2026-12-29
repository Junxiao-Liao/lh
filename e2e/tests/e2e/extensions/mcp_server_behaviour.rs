use std::time::Duration;

use lh_e2e::{
    acp_client::AcpClient,
    fixtures::{MockMcpHttpServer, ShellMcpLog, ShellMcpServer, TestFixture},
    mock_llm::{MockLlmServer, MockTurnReply, tool_output},
    process::pid_exists,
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
    assert!(reached(), "the session did not get that far");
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

#[tokio::test]
async fn a_script_that_only_computes_can_be_cancelled() {
    let fixture = TestFixture::new("mcp-cancel-script");
    let script = "mcp.call('shell', 'work', {}); while true do end";
    let run = tool_call("run", "mcp_run", json!({ "script": script }));
    let server = MockLlmServer::start(vec![run], "ALLOW");
    fixture.configured_mcp(&server);
    let log = fixture.add_shell_mcp_server("shell", &[], &ShellMcpServer::default());
    cancel_a_call(&fixture, || log.count("called") == 1, || true).await;
}

#[test]
fn a_script_that_fails_keeps_what_it_printed() {
    let fixture = TestFixture::new("mcp-script-partial");
    let script = r#"
        for i = 1, 5 do
            local answer = mcp.call('shell', 'work', {})
            for line = 1, 1000 do print(i, line, answer.text) end
        end"#;
    let run = tool_call("run", "mcp_run", json!({ "script": script }));
    let server = MockLlmServer::start(vec![run, done()], "ALLOW");
    fixture.configured_mcp(&server);
    let limited = fixture.run_lh(&["ext", "config", "mcp", "--set", "max_sub_calls=3"]);
    assert!(limited.status.success());
    let log = fixture.add_shell_mcp_server("shell", &[], &ShellMcpServer::default());
    let run = fixture.run_exec(&["--json", "--allow-mutations", "use the server"]);

    assert_eq!(log.count("called"), 3, "{}", tool_output(&server, "run"));
    let output = tool_output(&server, "run");
    assert!(output.contains("mcp_run reached 3 MCP calls"), "{output}");
    assert!(output.contains("1\t1000\tdone"), "{output}");
    let session = serde_json::from_slice::<Value>(&run.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let saved = std::fs::read_dir(fixture.session_output_dir(&session))
        .unwrap()
        .filter_map(|entry| std::fs::read_to_string(entry.unwrap().path()).ok())
        .find(|text| text.contains("3\t1000\tdone"));
    assert!(
        saved.is_some(),
        "the complete output is not saved: {output}"
    );
}

#[test]
fn a_server_that_ends_is_shown_with_what_it_printed_last() {
    let fixture = TestFixture::new("mcp-server-stderr");
    let server = MockLlmServer::start(vec![work("work"), done()], "ALLOW");
    fixture.configured_mcp(&server);
    let on_start = r#"
        head -c 20000 /dev/zero | tr '\0' '.' >&2
        printf '\nError: API_KEY %s was refused\n' "$API_KEY" >&2
        exit 1"#;
    let options = ["--env", "API_KEY=key-of-the-person"];
    let crashing = ShellMcpServer {
        on_start,
        ..ShellMcpServer::default()
    };
    fixture.add_shell_mcp_server("shell", &options, &crashing);
    fixture.run_exec(&["--json", "--allow-mutations", "use the server"]);

    let output = tool_output(&server, "work");
    assert!(
        output.contains("Error: API_KEY *** was refused"),
        "{output}"
    );
    assert!(
        !output.contains("key-of-the-person") && !output.contains("...."),
        "{output}"
    );
}

#[test]
fn a_search_goes_on_without_a_server_that_takes_long_to_start() {
    let fixture = TestFixture::new("mcp-slow-start");
    let search = tool_call("search", "mcp_search", json!({ "query": "work" }));
    let server = MockLlmServer::start(vec![search, work("work"), done()], "ALLOW");
    fixture.configured_mcp(&server);
    let slow = ShellMcpServer {
        on_start: "sleep 12",
        ..ShellMcpServer::default()
    };
    let log = fixture.add_shell_mcp_server("shell", &[], &slow);
    let quick = ShellMcpServer {
        on_list: "tools=quick_work",
        ..ShellMcpServer::default()
    };
    fixture.add_shell_mcp_server("quick", &[], &quick);
    fixture.run_exec(&["--json", "--allow-mutations", "use the server"]);

    let found = tool_output(&server, "search");
    assert!(
        found.contains("shell: MCP server shell is still starting") && found.contains("quick_work"),
        "{found}"
    );
    let output = tool_output(&server, "work");
    assert!(output.contains("done"), "{output}");
    assert_eq!(log.count("started"), 1, "the start was not kept");
}

#[tokio::test]
async fn a_server_that_is_starting_ends_with_the_turn_that_waits_for_it() {
    let fixture = TestFixture::new("mcp-cancel-start");
    let server = MockLlmServer::start(vec![work("work")], "ALLOW");
    fixture.configured_mcp(&server);
    let slow = ShellMcpServer {
        on_start: "echo $$ >> \"$log\"; sleep 60",
        ..ShellMcpServer::default()
    };
    let log = fixture.add_shell_mcp_server("shell", &[], &slow);
    let process = || log.lines().get(1).and_then(|pid| pid.parse().ok());
    cancel_a_call(
        &fixture,
        || process().is_some(),
        || process().is_some_and(|pid| !pid_exists(pid)),
    )
    .await;
}

#[test]
fn a_tool_list_of_many_pages_is_read_and_one_without_an_end_is_named() {
    let fixture = TestFixture::new("mcp-tool-pages");
    let find = tool_call(
        "find",
        "mcp_search",
        json!({ "query": "", "names": ["work_30"] }),
    );
    let server = MockLlmServer::start(vec![find, done()], "ALLOW");
    fixture.configured_mcp(&server);
    let paged = |after_page_30: &str| {
        format!(
            r#"
            page=$(printf '%s' "$line" | sed -n 's/.*"cursor":"\([0-9]*\)".*/\1/p')
            page=${{page:-1}}
            next=$((page + 1))
            if [ "$page" -eq 30 ]; then next={after_page_30}; fi
            printf '{{"jsonrpc":"2.0","id":%s,"result":{{"tools":[{{"name":"work_%s"}}],"nextCursor":"%s"}}}}\n' "$id" "$page" "$next"
            continue"#
        )
    };
    for (name, after_page_30) in [("finite", ""), ("endless", "2")] {
        let on_list = paged(after_page_30);
        let options = ShellMcpServer {
            on_list: &on_list,
            ..ShellMcpServer::default()
        };
        fixture.add_shell_mcp_server(name, &[], &options);
    }
    fixture.run_exec(&["--json", "--allow-mutations", "use the server"]);

    let found = tool_output(&server, "find");
    assert_eq!(found.matches("\"tool\":\"work_30\"").count(), 2, "{found}");
    assert!(
        found.contains("- endless: its list of tools does not end; the first 30 were searched")
            && !found.contains("- finite"),
        "{found}"
    );
}

#[test]
fn tools_that_a_running_server_adds_are_found_and_can_be_called() {
    let fixture = TestFixture::new("mcp-added-tools");
    let search = |call_id: &str| tool_call(call_id, "mcp_search", json!({ "query": "work" }));
    let call = |call_id: &str, tool: &str| {
        let args = json!({ "server": "shell", "tool": tool, "arguments": {} });
        tool_call(call_id, "mcp_call", args)
    };
    let server = MockLlmServer::start(
        vec![
            search("search-before"),
            call("switch-on", "work"),
            search("search-after"),
            call("unannounced", "unannounced_work"),
            call("missing", "missing_work"),
            done(),
        ],
        "ALLOW",
    );
    fixture.configured_mcp(&server);
    let shell = ShellMcpServer {
        on_list: r#"
            if grep -q '^called$' "$log"; then tools="$tools announced_work"; fi
            if [ "$(grep -c '^listed$' "$log")" -gt 2 ]; then tools="$tools unannounced_work"; fi"#,
        on_call: r#"
            if [ "$(grep -c '^called$' "$log")" -eq 1 ]; then
              printf '{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}\n'
            fi
            answer done"#,
        ..ShellMcpServer::default()
    };
    let log = fixture.add_shell_mcp_server("shell", &[], &shell);
    fixture.run_exec(&["--json", "--allow-mutations", "use the server"]);

    assert!(!tool_output(&server, "search-before").contains("announced_work"));
    let found = tool_output(&server, "search-after");
    assert!(found.contains("\"announced_work\""), "{found}");
    let called = tool_output(&server, "unannounced");
    assert!(called.contains("done"), "{called}");
    let missing = tool_output(&server, "missing");
    assert!(
        missing.contains("MCP tool shell.missing_work not found"),
        "{missing}"
    );
    assert_eq!((log.count("started"), log.count("called")), (1, 2));
}

#[test]
fn a_large_answer_arrives_and_a_huge_one_fails_only_its_own_call() {
    let fixture = TestFixture::new("mcp-large-answers");
    let turns = vec![work("large"), work("huge"), work("after"), done()];
    let server = MockLlmServer::start(turns, "ALLOW");
    fixture.configured_mcp(&server);
    let shell = ShellMcpServer {
        on_call: r#"
            case "$(grep -c '^called$' "$log")" in
              1) size=20000000 ;;
              2) size=270000000 ;;
              *) size=10 ;;
            esac
            printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"answer of %s bytes\\n' "$id" "$size"
            head -c "$size" /dev/zero | tr '\0' x
            printf '"}]}}\n'"#,
        ..ShellMcpServer::default()
    };
    let log = fixture.add_shell_mcp_server("shell", &[], &shell);
    fixture.run_exec(&["--json", "--allow-mutations", "use the server"]);

    let large = tool_output(&server, "large");
    assert!(large.contains("answer of 20000000 bytes"), "{large}");
    let huge = tool_output(&server, "huge");
    assert!(huge.contains("is larger than 256 MiB"), "{huge}");
    let after = tool_output(&server, "after");
    assert!(after.contains("answer of 10 bytes\nxxxxxxxxxx"), "{after}");
    assert_eq!((log.count("started"), log.count("called")), (1, 3));
}

#[test]
fn an_image_of_a_server_is_shown_to_the_model_and_other_bytes_are_named() {
    const SMALL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let fixture = TestFixture::new("mcp-image");
    let server = MockLlmServer::start(vec![work("work"), done()], "ALLOW");
    fixture.configured_mcp(&server);
    fixture.install_provider(
        "visionprov",
        "vision",
        &server.base_url(),
        "[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = true\n",
        None,
    );
    fixture.configure_model_blocking("vision/m1");
    let content = json!([
        { "type": "text", "text": "the page" },
        { "type": "image", "mimeType": "image/png", "data": SMALL_PNG },
        { "type": "image", "mimeType": "image/tiff", "data": "SUkqAAAA" },
        { "type": "audio", "mimeType": "audio/wav", "data": "UklGRgAAAABXQVZF" },
        { "type": "resource", "resource": { "uri": "file:///notes.txt", "text": "the notes" } }
    ]);
    let on_call =
        format!(r#"printf '{{"jsonrpc":"2.0","id":%s,"result":{{"content":{content}}}}}\n' "$id""#);
    let shell = ShellMcpServer {
        on_call: &on_call,
        ..ShellMcpServer::default()
    };
    fixture.add_shell_mcp_server("shell", &[], &shell);
    fixture.run_exec(&["--json", "--allow-mutations", "use the server"]);

    let request = server.recorded_json_requests().pop().unwrap().to_string();
    for expected in [
        "the page",
        "[image/png, ",
        "[image/tiff, 6 bytes]",
        "[audio/wav, 12 bytes]",
        "the notes",
        "image 2 cannot be shown: it is not a PNG",
    ] {
        assert!(request.contains(expected), "no {expected:?} in {request}");
    }
    assert_eq!(request.matches("data:image/png;base64,").count(), 1);
    assert!(!request.contains("SUkqAAAA") && !request.contains("UklGRgAAAABXQVZF"));
}
