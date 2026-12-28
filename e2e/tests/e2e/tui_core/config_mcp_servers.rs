use std::time::Duration;

use lh_e2e::fixtures::{MockMcpHttpServer, TestFixture, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use lh_e2e::pty::{Pty, line_containing, mouse_click, text_position, wait_for, wait_for_screen};
use serde_json::json;

const DOWN: &str = "\x1b[B";
const UP: &str = "\x1b[A";
const RIGHT: &str = "\x1b[C";
const END: &str = "\x1b[F";
const ESC: &str = "\x1b";
const CTRL_R: &str = "\x12";

fn fixture_with_mcp(tag: &str, server: &MockLlmServer) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.configured_mock_server(&server.base_url());
    assert!(
        fixture
            .run_lh(&["install", "official:mcp"])
            .status
            .success()
    );
    fixture.configure_key("approval.mode", "yolo");
    fixture
}

fn configured_servers(fixture: &TestFixture) -> String {
    let output = fixture.run_lh(&["ext", "mcp", "list"]);
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn press(pty: &mut Pty, keys: &str) {
    pty.write(keys).unwrap();
}

fn open_mcp_settings(pty: &mut Pty) -> String {
    press(pty, "\r");
    wait_for(pty, "+ Add server")
}

fn open_mcp_settings_from_transcript(pty: &mut Pty) -> String {
    press(pty, "/config\r");
    wait_for(pty, "› config");
    press(pty, "\t\t\t");
    wait_for(pty, "Add your own extension");
    press(pty, "\x1b[H\x1b[B");
    wait_for_screen(
        pty,
        |s| line_containing(s, "▶ mcp").is_some(),
        "the mcp row",
    );
    open_mcp_settings(pty)
}

fn row_contains(screen: &str, name: &str, expected: &str) -> bool {
    screen
        .lines()
        .any(|line| line.contains(name) && line.contains(expected))
}

fn leave_mcp_settings(pty: &mut Pty) -> String {
    press(pty, ESC);
    wait_for_screen(
        pty,
        |s| (s.contains("applied mcp") || s.contains("reloaded")) && !s.contains("+ Add server"),
        "the saved servers",
    )
}

#[test]
fn an_mcp_server_added_in_config_is_usable_and_can_be_switched_off_and_removed() {
    let mcp = MockMcpHttpServer::start(vec![json!({
        "name": "math_add",
        "description": "Add two integers",
        "inputSchema": { "type": "object" }
    })]);
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "search-docs".to_owned(),
            name: "mcp_search".to_owned(),
            args: json!({ "server": "docs", "query": "math", "refresh": true }),
        },
        MockTurnReply::Text {
            text: "SEARCH_DONE".to_owned(),
            delay_ms: 0,
        },
    ]);
    let fixture = fixture_with_mcp("config-mcp-http", &server);
    let mut pty = fixture.spawn_tui(80, 34);
    wait_for(&mut pty, "Quick Start");
    open_mcp_settings_from_transcript(&mut pty);

    press(&mut pty, &format!("{END}\r"));
    wait_for(&mut pty, "New MCP server");
    press(&mut pty, "docs\r");
    press(&mut pty, &format!("{DOWN}{RIGHT}"));
    wait_for(&mut pty, "Headers");
    press(&mut pty, &format!("{DOWN}\r{}\r", mcp.mcp_url()));
    press(
        &mut pty,
        &format!("{DOWN}\rAuthorization='Bearer hidden-token'\r"),
    );
    let form = wait_for_screen(
        &mut pty,
        |s| row_contains(s, "Headers", "Authorization"),
        "the header name",
    );
    assert!(!form.contains("hidden-token"), "{form}");
    press(&mut pty, ESC);
    wait_for_screen(
        &mut pty,
        |s| row_contains(s, "docs", "✓ on · http") && row_contains(s, "docs", "project"),
        "the new server",
    );
    leave_mcp_settings(&mut pty);
    wait_for_screen(
        &mut pty,
        |s| row_contains(s, "▶ mcp", "✓ on · 1 server"),
        "the number of servers",
    );
    assert_eq!(
        configured_servers(&fixture),
        format!("docs [on] (http, project): {}", mcp.mcp_url())
    );

    press(&mut pty, ESC);
    wait_for(&mut pty, "2 installed");
    press(&mut pty, ESC);
    wait_for_screen(&mut pty, |s| !s.contains("› config"), "config closes");
    press(&mut pty, "SEARCH_THE_DOCS\r");
    wait_for(&mut pty, "SEARCH_DONE");
    let found = tool_output(&server, "search-docs");
    assert!(found.contains("math_add"), "{found}");

    open_mcp_settings_from_transcript(&mut pty);
    press(&mut pty, &format!("{END}{UP} "));
    wait_for_screen(&mut pty, |s| row_contains(s, "docs", "off"), "switched off");
    leave_mcp_settings(&mut pty);
    assert!(configured_servers(&fixture).starts_with("docs [off] (http, project)"));

    open_mcp_settings(&mut pty);
    press(&mut pty, &format!("{END}{UP}{CTRL_R}"));
    wait_for_screen(
        &mut pty,
        |s| row_contains(s, "docs", "removed") && s.contains("ctrl+r restore"),
        "marked as removed",
    );
    leave_mcp_settings(&mut pty);
    assert_eq!(configured_servers(&fixture), "no MCP servers configured");
}

#[tokio::test]
async fn global_mcp_servers_get_project_changes_and_incomplete_ones_are_not_saved() {
    let server = MockLlmServer::start_texts(Vec::new());
    let fixture = fixture_with_mcp("config-mcp-scopes", &server);
    let added = fixture.run_lh(&[
        "ext",
        "mcp",
        "add",
        "files",
        "--",
        r"C:\tools\serve",
        r"C:\my files\",
        r#"it's "new""#,
        r"C:\it's",
    ]);
    assert!(added.status.success());
    let mut pty = fixture.spawn_tui(80, 34);
    wait_for(&mut pty, "Quick Start");
    let settings = open_mcp_settings_from_transcript(&mut pty);
    assert!(
        row_contains(&settings, "files", "✓ on · stdio")
            && row_contains(&settings, "files", "global"),
        "{settings}"
    );

    press(&mut pty, &format!("{END}{UP}{CTRL_R}"));
    wait_for(&mut pty, "files is a global server");
    press(&mut pty, "\r");
    let form = wait_for(&mut pty, "changes apply to this project only");
    assert!(
        form.contains(r#"C:\tools\serve 'C:\my files\'"#),
        "words are quoted only when needed: {form}"
    );
    press(
        &mut pty,
        &format!("{DOWN}{DOWN}\r{}\r", r"ROOT=C:\srv LABEL='two words'"),
    );
    wait_for_screen(
        &mut pty,
        |s| row_contains(s, "Environment", "LABEL, ROOT"),
        "the variable names",
    );
    press(&mut pty, ESC);
    wait_for_screen(
        &mut pty,
        |s| row_contains(s, "files", "stdio") && row_contains(s, "files", "project"),
        "the project copy",
    );
    press(&mut pty, &format!("{END}\rdraft\r"));
    wait_for(&mut pty, "! required");
    press(&mut pty, ESC);
    wait_for_screen(
        &mut pty,
        |s| row_contains(s, "draft", "incomplete"),
        "draft",
    );
    let page = leave_mcp_settings(&mut pty);
    assert!(page.contains("not saved, incomplete: draft"), "{page}");

    let columns =
        "SELECT command || ' ' || args_json || ' ' || coalesce(env_json, '-') FROM mcp_servers";
    let command = r#"C:\tools\serve ["C:\\my files\\","it's \"new\"","C:\\it's"]"#;
    assert_eq!(
        query_strings(&fixture.project_config_db(), columns).await,
        [format!(
            r#"{command} {{"LABEL":"two words","ROOT":"C:\\srv"}}"#
        )]
    );
    assert_eq!(
        query_strings(&fixture.global_config_db(), columns).await,
        [format!("{command} -")]
    );
    pty.wait_for_condition(
        |_| configured_servers(&fixture).contains("(stdio, project)"),
        "the project copy applies",
        Duration::from_secs(2),
    )
    .unwrap();
}

#[tokio::test]
async fn servers_removed_in_config_lose_their_tokens_and_new_ones_inherit_the_idle_timeout() {
    let server = MockLlmServer::start_texts(Vec::new());
    let fixture = fixture_with_mcp("config-mcp-tokens", &server);
    let added = fixture.run_lh(&[
        "ext",
        "mcp",
        "add",
        "private",
        "--url",
        "http://127.0.0.1:9/mcp",
        "--header",
        "X-Key={{secret:key}}",
    ]);
    assert!(added.status.success());
    let stored = fixture.run_lh_with_input(&["ext", "mcp", "secret", "private", "key"], "token\n");
    assert!(stored.status.success());
    let stored_tokens = "SELECT provider_id FROM credential WHERE provider_id LIKE '%private%'";
    assert_eq!(
        query_strings(&fixture.auth_db(), stored_tokens).await.len(),
        1
    );

    let mut pty = fixture.spawn_tui(80, 34);
    wait_for(&mut pty, "Quick Start");
    let settings = open_mcp_settings_from_transcript(&mut pty);
    let (x, y) = text_position(&settings, " global ").unwrap();
    mouse_click(&mut pty, x + 1, y);
    press(&mut pty, &format!("{END}{UP}{CTRL_R}"));
    wait_for_screen(
        &mut pty,
        |s| row_contains(s, "private", "removed"),
        "marked as removed",
    );
    press(
        &mut pty,
        &format!("{END}\rlocal\r{DOWN}{DOWN}\rserve\r{ESC}"),
    );
    wait_for_screen(
        &mut pty,
        |s| row_contains(s, "local", "stdio") && row_contains(s, "local", "global"),
        "the new server",
    );
    leave_mcp_settings(&mut pty);

    assert!(configured_servers(&fixture).starts_with("local [on] (stdio, global)"));
    assert!(
        query_strings(&fixture.auth_db(), stored_tokens)
            .await
            .is_empty()
    );
    assert_eq!(
        query_strings(
            &fixture.global_config_db(),
            "SELECT CAST(idle_timeout_secs AS TEXT) FROM mcp_servers"
        )
        .await,
        ["0"]
    );
}
