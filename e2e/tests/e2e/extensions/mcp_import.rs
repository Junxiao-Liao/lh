use std::fs;

use lh_e2e::{
    fixtures::{TestFixture, execute_statements_without_checkpoint},
    mock_llm::{MockLlmServer, MockTurnReply, tool_output},
};
use serde_json::json;

fn run_mcp(fixture: &TestFixture, args: &[&str]) -> (bool, String) {
    let output = fixture.run_lh(&[&["ext", "mcp"], args].concat());
    let text = [output.stdout, output.stderr].concat();
    (
        output.status.success(),
        String::from_utf8_lossy(&text).into_owned(),
    )
}

#[test]
fn an_import_adds_every_usable_server_and_names_the_others() {
    let fixture = TestFixture::new("mcp-import-mixed");
    let file = fixture.base.join("mcp.json");
    let servers = json!({
        "mcpServers": {
            "GitHub (work)": { "command": "github-mcp", "args": ["--port", 8080], "env": { "DEBUG": true, "RETRIES": 3 } },
            "GitHub-work": { "command": "other-mcp" },
            "my.server": { "type": "streamableHttp", "url": "http://127.0.0.1:9/mcp", "env": null },
            "no-command": { "args": [] },
            "strange": { "command": "strange-mcp", "env": { "KEY": ["a"] } }
        }
    });
    fs::write(&file, servers.to_string()).unwrap();
    let (added, report) = run_mcp(&fixture, &["import", file.to_str().unwrap()]);
    assert!(added, "{report}");
    for expected in [
        "GitHub (work) is now GitHub-work-2",
        "my.server is now my-server",
        "- no-command: ",
        "- strange: ",
    ] {
        assert!(report.contains(expected), "no {expected:?} in {report}");
    }
    let (_, list) = run_mcp(&fixture, &["list"]);
    assert_eq!(list.lines().count(), 3, "{list}");
    assert!(list.contains("github-mcp --port 8080"), "{list}");

    let unusable = json!({ "mcpServers": { "no-command": {} } });
    fs::write(&file, unusable.to_string()).unwrap();
    let (added, report) = run_mcp(&fixture, &["import", file.to_str().unwrap()]);
    assert!(!added && report.contains("- no-command: "), "{report}");
}

#[tokio::test]
async fn a_stored_server_that_cannot_be_read_is_named() {
    let fixture = TestFixture::new("mcp-unreadable-row");
    let turns = vec![
        MockTurnReply::ToolCall {
            call_id: "search".to_owned(),
            name: "mcp_search".to_owned(),
            args: json!({ "query": "echo" }),
        },
        MockTurnReply::Text {
            text: "done".to_owned(),
            delay_ms: 0,
        },
    ];
    let server = MockLlmServer::start(turns, "ALLOW");
    fixture.configured_mcp(&server);
    fixture.add_mock_stdio_mcp_server("healthy", &[]);
    fixture.add_mock_stdio_mcp_server("damaged", &[]);
    execute_statements_without_checkpoint(
        &fixture.global_config_db(),
        &["UPDATE mcp_servers SET args_json = 'not json' WHERE name = 'damaged'"],
    )
    .await;

    let (listed, list) = run_mcp(&fixture, &["list"]);
    assert!(
        listed && list.contains("damaged: cannot be read: invalid MCP JSON"),
        "{list}"
    );
    fixture.run_exec(&["--json", "--allow-mutations", "find the echo tool"]);
    let found = tool_output(&server, "search");
    assert!(
        found.contains("- damaged: invalid MCP JSON") && found.contains("stdio_echo"),
        "{found}"
    );
}
