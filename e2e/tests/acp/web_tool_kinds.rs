use lh_e2e::acp_client::AcpClient;
use lh_e2e::fixtures::{MockWebBackendServer, TestFixture, WebReply};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

use super::acp_initialize;

const TOOLS: [(&str, &str); 3] = [
    ("find_pages", "search"),
    ("open_page", "fetch"),
    ("weather", "other"),
];

fn install_web_tools(fixture: &TestFixture, web: &MockWebBackendServer) {
    let source = fixture.write_extension(
        "web-kinds",
        "name = \"webkinds\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\nprimitives = [\"fetch\"]\n",
        &format!(
            r#"local base = "{}"
local schema = {{ type = "object" }}
register_tool("find_pages", "Find pages", schema, function()
    return fetch(base .. "/find", {{ method = "POST", body = "sky" }}).body
end, "web_search")
register_tool("open_page", "Open a page", schema, function()
    return fetch(base .. "/page").body
end, "web_fetch")
register_tool("weather", "Show the weather", schema, function()
    return fetch(base .. "/weather").body
end)
"#,
            web.base_url()
        ),
    );
    fixture.install_extension(&source, None);
}

fn kinds_of_calls(client: &AcpClient) -> Vec<(String, String)> {
    client
        .notifications
        .iter()
        .map(|message| &message["params"]["update"])
        .filter(|update| update["title"].is_string() && update["toolCallId"].is_string())
        .map(|update| {
            (
                update["title"].as_str().unwrap().to_owned(),
                update["kind"].as_str().unwrap_or("other").to_owned(),
            )
        })
        .collect()
}

fn tool_call_of_request(params: &Value) -> Value {
    [&params["toolCall"], &params["subject"]["toolCall"]]
        .into_iter()
        .find(|tool_call| tool_call.is_object())
        .expect("a tool call")
        .clone()
}

async fn web_tools_are_shown_as_searches_and_page_visits(version: u64) {
    let fixture = TestFixture::new(&format!("acp-web-kinds-v{version}"));
    fixture.suppress_official_extensions();
    let web = MockWebBackendServer::start(|request| {
        WebReply::json(200, &json!({ "page": request.path }))
    });
    install_web_tools(&fixture, &web);
    let turns = TOOLS
        .map(|(name, _)| MockTurnReply::ToolCall {
            call_id: format!("call-{name}"),
            name: name.to_owned(),
            args: json!({}),
        })
        .into_iter()
        .chain([MockTurnReply::Text {
            text: "looked".to_owned(),
            delay_ms: 0,
        }])
        .collect();
    let server = MockLlmServer::start(turns, "REVIEW\nneeds user decision");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    acp_initialize(&mut client, version).await;
    let session = client.new_session(&fixture.root).await;

    let mut asked = Vec::new();
    let mut allow = |method: &str, params: &Value| {
        if method == "session/request_permission" {
            asked.push(tool_call_of_request(params));
            return json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } });
        }
        json!({})
    };
    let answered = client
        .call(
            "session/prompt",
            json!({ "sessionId": session, "prompt": [{ "type": "text", "text": "look at the sky" }] }),
            &mut allow,
        )
        .await;
    assert!(answered.get("error").is_none(), "{answered}");
    if version == 2 {
        client
            .wait_for_update(
                |message| {
                    message["params"]["update"]["state"] == "idle"
                        && !message["params"]["update"]["stopReason"].is_null()
                },
                &mut allow,
            )
            .await;
    }
    let expected = TOOLS.map(|(name, kind)| (name.to_owned(), kind.to_owned()));
    assert_eq!(kinds_of_calls(&client), expected);

    let requests: Vec<(&Value, &Value, &Value)> = asked
        .iter()
        .map(|call| {
            let input = &call["rawInput"];
            (&call["kind"], &input["method"], &input["url"])
        })
        .collect();
    let address = |path: &str| json!(format!("{}{path}", web.base_url()));
    assert_eq!(
        requests,
        [
            (&json!("fetch"), &json!("POST"), &address("/find")),
            (&json!("fetch"), &json!("GET"), &address("/page")),
            (&json!("execute"), &Value::Null, &Value::Null),
        ]
    );

    client.close_session(&session).await;
    client.notifications.clear();
    let (method, replay) = if version == 1 {
        ("session/load", Value::Null)
    } else {
        ("session/resume", json!({ "type": "start" }))
    };
    let mut params = json!({ "sessionId": session, "cwd": fixture.root, "mcpServers": [] });
    if !replay.is_null() {
        params["replayFrom"] = replay;
    }
    let opened = client.call(method, params, |_, _| json!({})).await;
    assert!(opened.get("error").is_none(), "{opened}");
    assert_eq!(kinds_of_calls(&client), expected, "after {method}");
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn web_tools_have_their_own_kinds_v1() {
    web_tools_are_shown_as_searches_and_page_visits(1).await;
}

#[tokio::test]
async fn web_tools_have_their_own_kinds_v2() {
    web_tools_are_shown_as_searches_and_page_visits(2).await;
}
