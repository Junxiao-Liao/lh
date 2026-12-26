use lh_e2e::{
    fixtures::{MockMcpHttpServer, TestFixture},
    mock_llm::{MockLlmServer, MockTurnReply, tool_output},
};
use serde_json::{Value, json};

const UNREACHABLE_URL: &str = "http://127.0.0.1:9/mcp";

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

fn weather_server() -> MockMcpHttpServer {
    MockMcpHttpServer::start(vec![json!({
        "name": "forecast",
        "description": "Weather forecast for a city",
        "inputSchema": { "type": "object", "properties": { "city": { "type": "string" } } }
    })])
}

#[test]
fn an_unreachable_server_does_not_hide_the_tools_of_the_others() {
    let fixture = TestFixture::new("mcp-search-partial");
    let weather = weather_server();
    let script = "local tools, unavailable = mcp.search('weather'); return { tool = tools[1].tool, server = unavailable[1].server, reason = unavailable[1].reason }";
    let server = MockLlmServer::start(
        vec![
            tool_call("search-all", "mcp_search", json!({ "query": "weather" })),
            tool_call("search-script", "mcp_run", json!({ "script": script })),
            tool_call(
                "search-broken",
                "mcp_search",
                json!({ "query": "weather", "server": "broken" }),
            ),
            done(),
        ],
        "ALLOW",
    );
    fixture.configured_mcp(&server);
    fixture.add_mcp_server("broken", &["--url", UNREACHABLE_URL]);
    fixture.add_mcp_server("weather", &["--url", &weather.mcp_url()]);
    fixture.run_exec(&["--json", "--allow-mutations", "find weather tools"]);

    let all = tool_output(&server, "search-all");
    assert!(
        all.contains("\"tool\": \"forecast\""),
        "the healthy server is missing: {all}"
    );
    assert!(
        all.contains("- broken: failed to connect"),
        "the unreachable server is not reported: {all}"
    );
    let scripted = tool_output(&server, "search-script");
    assert!(
        scripted.contains("\"tool\":\"forecast\"")
            && scripted.contains("\"server\":\"broken\"")
            && scripted.contains("failed to connect"),
        "script result: {scripted}"
    );
    let broken = tool_output(&server, "search-broken");
    assert!(
        broken.contains("failed to connect to MCP server broken") && !broken.contains("forecast"),
        "a search limited to the broken server must fail: {broken}"
    );
}

#[test]
fn a_search_fails_when_no_server_can_be_reached() {
    let fixture = TestFixture::new("mcp-search-all-down");
    let server = MockLlmServer::start(
        vec![
            tool_call("search-all", "mcp_search", json!({ "query": "weather" })),
            done(),
        ],
        "ALLOW",
    );
    fixture.configured_mcp(&server);
    fixture.add_mcp_server("first", &["--url", UNREACHABLE_URL]);
    fixture.add_mcp_server("second", &["--url", UNREACHABLE_URL]);
    fixture.run_exec(&["--json", "--allow-mutations", "find weather tools"]);

    let output = tool_output(&server, "search-all");
    assert!(
        output.contains("- first: failed to connect")
            && output.contains("- second: failed to connect")
            && !output.contains("no matching MCP tools found"),
        "every failure must be named: {output}"
    );
}

#[test]
fn a_search_names_every_match_it_does_not_show() {
    let fixture = TestFixture::new("mcp-search-more");
    let names: Vec<String> = (1..=30)
        .map(|number| format!("issue_{number:02}"))
        .collect();
    let tools = names
        .iter()
        .map(|name| json!({ "name": name, "inputSchema": { "type": "object" } }))
        .collect();
    let tracker = MockMcpHttpServer::start(tools);
    let search = |call_id: &str, args: Value| tool_call(call_id, "mcp_search", args);
    let script = "local tools, _, more = mcp.search('issue', { limit = 28 }); return #tools .. ' and ' .. table.concat(more, '+')";
    let server = MockLlmServer::start(
        vec![
            search("default", json!({ "query": "issue" })),
            search("twenty", json!({ "query": "issue", "limit": 20 })),
            search("by-name", json!({ "names": &names[..20] })),
            tool_call("script", "mcp_run", json!({ "script": script })),
            done(),
        ],
        "ALLOW",
    );
    fixture.configured_mcp(&server);
    fixture.add_mcp_server("tracker", &["--url", &tracker.mcp_url()]);
    fixture.run_exec(&["--json", "--allow-mutations", "find issue tools"]);

    let shown = |call_id: &str| {
        let output = tool_output(&server, call_id);
        (output.matches("\"input_schema\"").count(), output)
    };
    let (count, output) = shown("default");
    assert_eq!(count, 5, "{output}");
    assert!(
        output.contains("25 more match: tracker.issue_06, tracker.issue_07"),
        "{output}"
    );
    let (count, output) = shown("twenty");
    assert_eq!(count, 20, "{output}");
    assert!(output.contains("10 more match: "), "{output}");
    let (count, output) = shown("by-name");
    assert_eq!(count, 20, "{output}");
    assert!(!output.contains("more match"), "{output}");
    let (_, output) = shown("script");
    assert!(
        output.contains("28 and tracker.issue_29+tracker.issue_30"),
        "{output}"
    );
}

#[test]
fn a_long_error_page_of_a_server_is_shown_from_its_start() {
    let fixture = TestFixture::new("mcp-long-error-page");
    let broken = MockMcpHttpServer::start(vec![]);
    broken.refuse_everything(format!(
        "the database is down\n{}END-OF-THE-PAGE",
        "<br>".repeat(10_000)
    ));
    let search = tool_call("search", "mcp_search", json!({ "query": "issue" }));
    let server = MockLlmServer::start(vec![search, done()], "ALLOW");
    fixture.configured_mcp(&server);
    fixture.add_mcp_server("broken", &["--url", &broken.mcp_url()]);
    fixture.run_exec(&["--json", "--allow-mutations", "find issue tools"]);

    let output = tool_output(&server, "search");
    assert!(
        output.contains("HTTP 500: the database is down") && output.contains('…'),
        "{output}"
    );
    assert!(!output.contains("END-OF-THE-PAGE"), "{output}");
}
