use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use lh_e2e::{
    acp_client::AcpClient,
    fixtures::{TestFixture, query_strings},
    mock_llm::{MockLlmServer, MockTurnReply},
};
use serde_json::{Value, json};

pub(super) const ERRORS: &str =
    "SELECT component || '|' || event || '|' || message || '|' || times FROM errors ORDER BY id";

pub(super) fn log_path(fixture: &TestFixture) -> PathBuf {
    fixture.roots().log_database()
}

pub(super) async fn fixture_with_replies(
    tag: &str,
    replies: Vec<MockTurnReply>,
) -> (TestFixture, MockLlmServer) {
    let server = MockLlmServer::start_texts(replies);
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    (fixture, server)
}

pub(super) fn refusal(code: &str) -> MockTurnReply {
    MockTurnReply::Status {
        status: 400,
        content_type: "application/json",
        body: json!({ "error": { "message": format!("private text about {code}"), "code": code } })
            .to_string(),
    }
}

pub(super) fn text_reply(text: &str, delay_ms: u64) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms,
    }
}

pub(super) async fn open_session(fixture: &TestFixture) -> (AcpClient, String) {
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    (client, session_id)
}

pub(super) async fn prompt(client: &mut AcpClient, session_id: &str, text: &str) -> Value {
    client
        .call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": text }] }),
            |_, _| json!({}),
        )
        .await
}

pub(super) async fn wait_for_rows(
    fixture: &TestFixture,
    query: &str,
    accepted: impl Fn(&[String]) -> bool,
) -> Vec<String> {
    let path = log_path(fixture);
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        let rows = if path.is_file() && is_complete(&path).await {
            query_strings(&path, query).await
        } else {
            Vec::new()
        };
        if accepted(&rows) {
            return rows;
        }
        assert!(
            Instant::now() < deadline,
            "{query} in {} still gives {rows:?}",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn is_complete(path: &std::path::Path) -> bool {
    !query_strings(
        path,
        "SELECT name FROM sqlite_master WHERE name = 'cpu_profiles'",
    )
    .await
    .is_empty()
}

pub(super) async fn stop(mut client: AcpClient) {
    client.close_stdin();
    let status = tokio::time::timeout(Duration::from_secs(10), client.child.wait())
        .await
        .expect("lh acp did not exit within 10 s after its input was closed")
        .unwrap();
    assert!(status.success(), "lh acp ended with {status}");
}
