use std::fs;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use lh_e2e::{
    acp_client::AcpClient,
    fixtures::{ShellMcpServer, TestFixture},
    mock_llm::{MockLlmServer, MockTurnReply},
};
use serde_json::{Value, json};

use super::acp_prompt_text;

const SMALL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn call(name: &str, args: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: "shows-pictures".to_owned(),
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

fn result_content(client: &AcpClient) -> Vec<Value> {
    client
        .notifications
        .iter()
        .map(|message| &message["params"]["update"])
        .filter(|update| {
            update["toolCallId"] == "shows-pictures" && update["status"] == "completed"
        })
        .filter_map(|update| update["content"].as_array())
        .flatten()
        .map(|item| item["content"].clone())
        .collect()
}

fn pictures(content: &[Value]) -> Vec<&Value> {
    content
        .iter()
        .filter(|block| block["type"] == "image")
        .collect()
}

async fn connect(fixture: &TestFixture, version: u64) -> AcpClient {
    let mut client = fixture.spawn_acp().await;
    if version == 1 {
        client.initialize_v1().await;
    } else {
        client.initialize_v2().await;
    }
    client
}

async fn result_of_a_turn(fixture: &TestFixture, version: u64) -> (String, Vec<Value>) {
    let mut client = connect(fixture, version).await;
    let session = client.new_session(&fixture.root).await;
    acp_prompt_text(&mut client, &session, "show the pictures").await;
    if version == 2 {
        client.wait_v2_turn_end().await;
    }
    let content = result_content(&client);
    client.close_session(&session).await;
    client.close_stdin();
    let _ = client.child.wait().await;
    (session, content)
}

async fn result_after_reopening(fixture: &TestFixture, session: &str, version: u64) -> Vec<Value> {
    let mut client = connect(fixture, version).await;
    let (method, params) = if version == 1 {
        (
            "session/load",
            json!({ "sessionId": session, "cwd": fixture.root, "mcpServers": [] }),
        )
    } else {
        (
            "session/resume",
            json!({ "sessionId": session, "cwd": fixture.root, "replayFrom": { "type": "start" } }),
        )
    };
    let opened = client.call(method, params, |_, _| json!({})).await;
    assert!(opened.get("error").is_none(), "{opened}");
    let content = result_content(&client);
    let _ = client.child.kill().await;
    content
}

#[test]
fn a_picture_that_was_read_is_sent_live_and_when_the_session_is_opened_again() {
    for version in [1, 2] {
        let server = MockLlmServer::start_texts(vec![
            call("read", json!({ "path": "a picture.png" })),
            done(),
        ]);
        let fixture = TestFixture::new(&format!("acp-picture-v{version}"));
        fixture.suppress_official_extensions();
        fixture.install_mock_provider(&server.base_url());
        fixture.configure_model_blocking("mock/m1");
        fs::write(
            fixture.root.join("a picture.png"),
            STANDARD.decode(SMALL_PNG).unwrap(),
        )
        .unwrap();
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let (session, live) = result_of_a_turn(&fixture, version).await;
            let shown = pictures(&live);
            assert_eq!(shown.len(), 1, "v{version}: {live:?}");
            let bytes = STANDARD.decode(shown[0]["data"].as_str().unwrap()).unwrap();
            assert!(bytes.starts_with(b"\x89PNG"));
            assert_eq!(shown[0]["mimeType"], "image/png");
            assert_eq!(shown[0]["_meta"], json!({ "width": 1, "height": 1 }));
            let uri = shown[0]["uri"].as_str().unwrap();
            assert!(
                uri.starts_with("file:///") && uri.ends_with("/a%20picture.png"),
                "{uri}"
            );
            let replayed = result_after_reopening(&fixture, &session, version).await;
            assert_eq!(pictures(&replayed), shown, "v{version}: {replayed:?}");
        });
    }
}

#[test]
fn only_the_first_four_pictures_of_an_mcp_result_are_sent() {
    let server = MockLlmServer::start_texts(vec![
        call(
            "mcp_call",
            json!({ "server": "shell", "tool": "work", "arguments": {} }),
        ),
        done(),
    ]);
    let fixture = TestFixture::new("acp-mcp-pictures");
    fixture.configured_mcp(&server);
    fixture.configure_scoped_value(
        "approval.mode",
        "yolo",
        lh_core::api::config::WriteScope::Project,
    );
    let picture = json!({ "type": "image", "mimeType": "image/png", "data": SMALL_PNG });
    let content = json!(vec![picture; 6]);
    let on_call =
        format!(r#"printf '{{"jsonrpc":"2.0","id":%s,"result":{{"content":{content}}}}}\n' "$id""#);
    fixture.add_shell_mcp_server(
        "shell",
        &[],
        &ShellMcpServer {
            on_call: &on_call,
            ..ShellMcpServer::default()
        },
    );
    let (_, content) = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(result_of_a_turn(&fixture, 1));
    let shown = pictures(&content);
    assert_eq!(shown.len(), 4, "{content:?}");
    assert!(shown.iter().all(|picture| picture["uri"].is_null()));
    assert_eq!(content.last().unwrap()["text"], "+2 images not shown here");
}
