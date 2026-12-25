use std::fs;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

use super::session_id;

const SMALL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

fn text_reply(text: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    }
}

fn tool_reply(call_id: &str, name: &str, args: Value) -> MockTurnReply {
    MockTurnReply::ToolCall {
        call_id: call_id.to_owned(),
        name: name.to_owned(),
        args,
    }
}

fn image_urls(request: &Value) -> Vec<String> {
    request["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|message| message["content"].as_array())
        .flatten()
        .filter_map(|part| part.pointer("/image_url/url").and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}

#[test]
fn image_read_by_a_vision_model_is_sent_with_the_next_request() {
    let fixture = TestFixture::new("read-image");
    fixture.suppress_official_extensions();
    fs::write(
        fixture.root.join("picture.png"),
        STANDARD.decode(SMALL_PNG).unwrap(),
    )
    .unwrap();
    let server = MockLlmServer::start(
        vec![
            tool_reply("read-image", "read", json!({ "path": "picture.png" })),
            text_reply("image seen"),
            text_reply("image gone"),
        ],
        "ALLOW",
    );
    fixture.install_provider(
        "mockprov",
        "mock",
        &server.base_url(),
        "[[provider.models]]\nid = \"vision\"\ncontext_window = 32768\ninput_image = true\n",
        None,
    );
    fixture.configure_model_blocking("mock/vision");
    let output = fixture.run_exec(&["--json", "describe the picture"]);

    let stored = fs::read_dir(fixture.session_output_dir(&session_id(&output)))
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .find(|path| path.extension().is_some_and(|extension| extension == "png"))
        .expect("the image read must keep a png copy in the session output");
    let requests = server.recorded_json_requests();
    let images = image_urls(requests.last().unwrap());
    assert_eq!(images.len(), 1, "requests: {requests:?}");
    let encoded = images[0]
        .strip_prefix("data:image/png;base64,")
        .unwrap_or_else(|| panic!("unexpected image url: {}", images[0]));
    assert_eq!(
        STANDARD.decode(encoded).unwrap(),
        fs::read(&stored).unwrap()
    );

    fs::remove_file(&stored).unwrap();
    fixture.run_exec(&["--json", "--session", &session_id(&output), "look again"]);
    let requests = server.recorded_json_requests();
    let last = requests.last().unwrap();
    assert!(image_urls(last).is_empty(), "{last}");
    assert!(
        last.to_string()
            .contains("its stored copy no longer exists"),
        "{last}"
    );
}
