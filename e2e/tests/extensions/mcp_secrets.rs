use std::{io::Write, process::Stdio, time::Duration};

use lh_e2e::{
    fixtures::{MockMcpHttpServer, TestFixture, query_strings},
    mock_llm::{MockLlmServer, MockTurnReply, tool_output},
    pty::wait_for,
};
use serde_json::json;

const STORED_TOKEN: &str = "token-from-the-store";

fn search_turn(call_id: &str) -> Vec<MockTurnReply> {
    vec![
        MockTurnReply::ToolCall {
            call_id: call_id.to_owned(),
            name: "mcp_search".to_owned(),
            args: json!({ "server": "private", "query": "ping", "refresh": true }),
        },
        MockTurnReply::Text {
            text: "done".to_owned(),
            delay_ms: 0,
        },
    ]
}

pub(crate) fn run_with_stdin(
    fixture: &TestFixture,
    args: &[&str],
    input: &str,
) -> std::process::Output {
    let mut child = fixture
        .command(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn stored_secret_owners(fixture: &TestFixture) -> Vec<String> {
    tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(query_strings(
            &fixture.auth_db(),
            "SELECT provider_id FROM credential",
        ))
}

#[test]
fn header_secrets_are_stored_used_and_removed_from_the_command_line() {
    let fixture = TestFixture::new("mcp-secret-store");
    let private = MockMcpHttpServer::start(vec![json!({
        "name": "ping",
        "description": "ping",
        "inputSchema": { "type": "object" }
    })]);
    let turns = ["search-missing", "search-stored", "search-removed"]
        .into_iter()
        .flat_map(search_turn)
        .collect();
    let server = MockLlmServer::start(turns, "ALLOW");
    fixture.configured_mcp(&server);
    let url = private.mcp_url();
    let options = [
        "--url",
        url.as_str(),
        "--header",
        "Authorization=Bearer {{secret:token}}",
    ];
    fixture.add_mcp_server("private", &options);

    fixture.run_exec(&["--json", "--allow-mutations", "search without a token"]);
    let missing = tool_output(&server, "search-missing");
    assert!(
        missing.contains("lh ext mcp secret private token"),
        "the error does not name the command: {missing}"
    );

    let stored = run_with_stdin(
        &fixture,
        &["ext", "mcp", "secret", "private", "token"],
        &format!("{STORED_TOKEN}\n"),
    );
    assert!(
        stored.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&stored.stderr)
    );
    assert!(!String::from_utf8_lossy(&stored.stdout).contains(STORED_TOKEN));
    fixture.run_exec(&["--json", "--allow-mutations", "search with the token"]);
    assert!(tool_output(&server, "search-stored").contains("\"tool\": \"ping\""));
    let sent = private.received_header_values("authorization");
    assert!(!sent.is_empty());
    assert!(
        sent.iter()
            .all(|value| value == &format!("Bearer {STORED_TOKEN}"))
    );

    let removed = fixture.run_lh(&["ext", "mcp", "secret", "private", "token", "--remove"]);
    assert!(removed.status.success());
    fixture.run_exec(&["--json", "--allow-mutations", "search again"]);
    assert!(tool_output(&server, "search-removed").contains("lh ext mcp secret private token"));
}

#[test]
fn removing_a_server_deletes_its_secrets_and_unknown_servers_are_refused() {
    let fixture = TestFixture::new("mcp-secret-cleanup");
    let unknown = run_with_stdin(
        &fixture,
        &["ext", "mcp", "secret", "private", "token"],
        "value\n",
    );
    assert!(!unknown.status.success());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("private"));

    let options = [
        "--url",
        "http://127.0.0.1:9/mcp",
        "--header",
        "X-Key={{secret:key}}",
    ];
    fixture.add_mcp_server("private", &options);
    fixture.add_mcp_server("private", &[&["--project"], options.as_slice()].concat());
    let empty = run_with_stdin(&fixture, &["ext", "mcp", "secret", "private", "key"], "\n");
    assert!(!empty.status.success());
    let stored = run_with_stdin(
        &fixture,
        &["ext", "mcp", "secret", "private", "key"],
        "value\n",
    );
    assert!(stored.status.success());
    assert_eq!(stored_secret_owners(&fixture), vec!["mcp:private"]);

    let remove = |args: &[&str]| {
        let output = fixture.run_lh(&[&["ext", "mcp", "remove", "private"], args].concat());
        assert!(
            output.status.success(),
            "stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    remove(&["--project"]);
    assert_eq!(
        stored_secret_owners(&fixture),
        vec!["mcp:private"],
        "the global server still needs its secret"
    );
    assert!(remove(&[]).contains("removed its stored secrets: key"));
    assert!(stored_secret_owners(&fixture).is_empty());

    fixture.add_mcp_server("private", &[&["--project"], options.as_slice()].concat());
    run_with_stdin(
        &fixture,
        &["ext", "mcp", "secret", "private", "key"],
        "value\n",
    );
    assert!(remove(&["--project"]).contains("lh ext mcp secret private <secret> --remove"));
    assert_eq!(
        stored_secret_owners(&fixture),
        vec!["mcp:private"],
        "another project may use the same server name"
    );
}

#[test]
fn the_secret_prompt_does_not_show_what_is_typed() {
    let fixture = TestFixture::new("mcp-secret-prompt");
    fixture.add_mcp_server(
        "private",
        &[
            "--url",
            "http://127.0.0.1:9/mcp",
            "--header",
            "X-Key={{secret:key}}",
        ],
    );
    let mut pty =
        fixture.spawn_tui_with_args(&["ext", "mcp", "secret", "private", "key"], &[], 100, 20);
    wait_for(&mut pty, "Value of secret key for MCP server private");
    pty.write(&format!("{STORED_TOKEN}\r")).unwrap();
    wait_for(&mut pty, "stored secret key");
    assert!(
        !pty.screen_text().contains(STORED_TOKEN),
        "the typed secret is visible: {}",
        pty.screen_text()
    );
    assert!(pty.wait_for_exit(Duration::from_secs(5)).unwrap().success());
    assert_eq!(stored_secret_owners(&fixture), vec!["mcp:private"]);
}
