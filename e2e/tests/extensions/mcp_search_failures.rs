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
