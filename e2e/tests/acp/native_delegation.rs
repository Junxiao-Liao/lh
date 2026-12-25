use lh_e2e::acp_client::AcpClient;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, captured_json_requests, request_tool_names};
use serde_json::{Value, json};

use super::{acp_initialize, acp_prompt_text};

const DELEGATING_TOOLS: [&str; 3] = ["subagent", "dynamic_workflow", "deep_research"];
const DELEGATING_COMMANDS: [&str; 2] = ["deep-research", "subtask"];

struct Opened {
    id: String,
    commands: Vec<String>,
}

fn command_names(list: &Value) -> Vec<String> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|command| command["name"].as_str().map(str::to_owned))
        .collect()
}

async fn open(
    client: &mut AcpClient,
    fixture: &TestFixture,
    method: &str,
    source: Option<&str>,
    native_delegation: Option<bool>,
) -> Opened {
    let mut params = json!({ "cwd": fixture.root, "mcpServers": [] });
    if let Some(source) = source {
        params["sessionId"] = json!(source);
    }
    if let Some(enabled) = native_delegation {
        params["_meta"] = json!({ "acpc/nativeDelegation": enabled });
    }
    let response = client.call(method, params, |_, _| json!({})).await;
    assert!(
        response.get("error").is_none(),
        "{method} failed: {response}"
    );
    let id = response["result"]["sessionId"]
        .as_str()
        .or(source)
        .expect("session id")
        .to_owned();
    let advertised = &response["result"]["availableCommands"];
    let commands = if advertised.is_array() {
        command_names(advertised)
    } else {
        let update = client
            .wait_for_update(
                |update| {
                    update["params"]["sessionId"] == id
                        && update["params"]["update"]["sessionUpdate"]
                            == "available_commands_update"
                },
                |_, _| json!({}),
            )
            .await;
        command_names(&update["params"]["update"]["availableCommands"])
    };
    Opened { id, commands }
}

async fn finished_prompt(
    client: &mut AcpClient,
    version: u64,
    session: &str,
    text: &str,
) -> String {
    client.notifications.clear();
    let answer = acp_prompt_text(client, session, text).await;
    if version == 2 {
        client
            .wait_for_update(
                |update| {
                    update["params"]["update"]["state"] == "idle"
                        && !update["params"]["update"]["stopReason"].is_null()
                },
                |_, _| json!({}),
            )
            .await;
    }
    format!("{answer} {}", json!(client.notifications))
}

async fn offered_tools(
    client: &mut AcpClient,
    server: &MockLlmServer,
    version: u64,
    session: &str,
) -> Vec<String> {
    let shown = finished_prompt(client, version, session, "which tools do you have").await;
    assert!(shown.contains("done"), "prompt failed: {shown}");
    let requests = captured_json_requests(server);
    request_tool_names(requests.last().expect("model request"))
}

fn assert_delegation(opened: &Opened, tools: &[String], expected: bool, step: &str) {
    for tool in DELEGATING_TOOLS {
        assert_eq!(
            tools.iter().any(|name| name == tool),
            expected,
            "{step}: {tool} in {tools:?}"
        );
    }
    for command in DELEGATING_COMMANDS {
        assert_eq!(
            opened.commands.iter().any(|name| name == command),
            expected,
            "{step}: /{command} in {:?}",
            opened.commands
        );
    }
    assert!(tools.iter().any(|name| name == "read"), "{step}: {tools:?}");
}

async fn assert_commands_are_refused(
    client: &mut AcpClient,
    server: &MockLlmServer,
    version: u64,
    session: &str,
) {
    for command in ["/subtask general count files", "/deep-research why"] {
        let before = server.request_count();
        let shown = finished_prompt(client, version, session, command).await;
        assert!(
            shown.contains("delegation is unavailable in this session"),
            "{command}: {shown}"
        );
        assert_eq!(server.request_count(), before, "{command} reached a model");
    }
}

async fn assert_support_is_advertised(client: &mut AcpClient, version: u64) {
    let init = acp_initialize(client, version).await;
    let capabilities = if version == 1 {
        &init["result"]["agentCapabilities"]
    } else {
        &init["result"]["capabilities"]
    };
    assert_eq!(capabilities["_meta"]["acpc/nativeDelegation"], true);
}

async fn client_can_switch_delegation_off(version: u64) {
    let fixture = TestFixture::new(&format!("acp-native-delegation-v{version}"));
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "done".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut client = fixture.spawn_acp().await;
    assert_support_is_advertised(&mut client, version).await;

    let usual = open(&mut client, &fixture, "session/new", None, None).await;
    let tools = offered_tools(&mut client, &server, version, &usual.id).await;
    assert_delegation(&usual, &tools, true, "untouched session");

    let off = open(&mut client, &fixture, "session/new", None, Some(false)).await;
    let tools = offered_tools(&mut client, &server, version, &off.id).await;
    assert_delegation(&off, &tools, false, "switched off");
    assert_commands_are_refused(&mut client, &server, version, &off.id).await;

    let source = Some(off.id.as_str());
    for (method, request, expected) in [
        ("session/fork", None, false),
        ("session/resume", None, false),
        ("session/resume", Some(true), true),
    ] {
        if method == "session/resume" {
            client.close_session(&off.id).await;
        }
        let opened = open(&mut client, &fixture, method, source, request).await;
        let tools = offered_tools(&mut client, &server, version, &opened.id).await;
        assert_delegation(&opened, &tools, expected, &format!("{method} {request:?}"));
    }
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_client_can_switch_native_delegation_off_v1() {
    client_can_switch_delegation_off(1).await;
}

#[tokio::test]
async fn acp_client_can_switch_native_delegation_off_v2() {
    client_can_switch_delegation_off(2).await;
}
