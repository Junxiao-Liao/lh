use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

#[test]
fn exec_per_model_format_override_dispatches_to_responses_endpoint() {
    let fixture = TestFixture::new("format-override");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "default format done".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "responses format done".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "rule format done".to_owned(),
                delay_ms: 0,
            },
        ],
        "allow",
    );
    fixture.install_provider(
        "mockformat",
        "mock",
        &server.base_url(),
        "[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n[[provider.models]]\nid = \"m2\"\ncontext_window = 32768\ninput_image = false\nformat = \"responses\"\n[[provider.format_rules]]\npattern = \"m3*\"\nformat = \"responses\"\n[[provider.models]]\nid = \"m3\"\ncontext_window = 32768\ninput_image = false\n",
        None,
    );
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&["--json", "Use default format"]);
    fixture.configure_model_blocking("mock/m2");
    assert_eq!(
        serde_json::from_slice::<Value>(
            &fixture.run_exec(&["--json", "Use responses format"]).stdout
        )
        .unwrap()["final_text"],
        "responses format done"
    );
    fixture.configure_model_blocking("mock/m3");
    assert_eq!(
        serde_json::from_slice::<Value>(&fixture.run_exec(&["--json", "Use rule format"]).stdout)
            .unwrap()["final_text"],
        "rule format done"
    );

    let paths = server.captured_paths();
    assert!(paths.iter().any(|path| path.ends_with("/chat/completions")));
    assert_eq!(
        paths
            .iter()
            .filter(|path| path.ends_with("/responses"))
            .count(),
        2
    );
}

#[test]
fn exec_catalog_endpoint_detection_routes_model_to_responses() {
    let fixture = TestFixture::new("catalog-format-detection");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "catalog responses done".to_owned(),
            delay_ms: 0,
        }],
        "allow",
    );
    let source = fixture.write_extension(
        "mock-catalog-ext",
        &format!("name = \"mockcatalog\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"{}\"\nformat = \"chat-completions\"\ncatalog_url = \"{}/models\"\ncatalog_reader = \"openai-list\"\n[provider.auth]\nkind = \"none\"\n", server.base_url(), server.base_url()),
        "return {}\n",
    );
    fixture.install_extension(&source, Some("mockcatalog"));
    fixture.configure_model_blocking("mock/m4");

    let output = fixture.run_exec(&["--json", "Use catalog detected format"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["final_text"],
        "catalog responses done"
    );
    let paths = server.captured_paths();
    assert!(paths.iter().any(|path| path.ends_with("/models")));
    assert!(paths.iter().any(|path| path.ends_with("/responses")));
}

#[test]
fn exec_persisted_wire_protocol_config_and_per_model_override_dispatch() {
    let fixture = TestFixture::new("wire-protocol-config");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "global protocol responses".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "global per-model chat".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "project per-model responses".to_owned(),
                delay_ms: 0,
            },
        ],
        "allow",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.configure_scoped_value("protocol", "responses", WriteScope::Global);
    assert_eq!(
        serde_json::from_slice::<Value>(&fixture.run_exec(&["--json", "Global protocol"]).stdout)
            .unwrap()["final_text"],
        "global protocol responses"
    );

    fixture.seed_model_protocol_scoped(WriteScope::Global, "mock/m1", "chat-completions");
    assert_eq!(
        serde_json::from_slice::<Value>(&fixture.run_exec(&["--json", "Global per-model"]).stdout)
            .unwrap()["final_text"],
        "global per-model chat"
    );

    fixture.seed_model_protocol_scoped(WriteScope::Project, "mock/m1", "responses");
    assert_eq!(
        serde_json::from_slice::<Value>(&fixture.run_exec(&["--json", "Project per-model"]).stdout)
            .unwrap()["final_text"],
        "project per-model responses"
    );

    let paths = server.captured_paths();
    assert_eq!(paths.len(), 3);
    assert!(paths[0].ends_with("/responses"));
    assert!(paths[1].ends_with("/chat/completions"));
    assert!(paths[2].ends_with("/responses"));
}

fn refusal(status: u16, message: &str) -> MockTurnReply {
    MockTurnReply::Status {
        status,
        content_type: "application/json",
        body: json!({ "error": { "message": message } }).to_string(),
    }
}

fn paths_and_answer(name: &str, replies: Vec<MockTurnReply>) -> (Vec<String>, Value) {
    let fixture = TestFixture::new(name);
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(replies, "allow");
    fixture.install_provider(
        "mockdefault",
        "mock",
        &server.base_url(),
        "[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\n[[provider.format_rules]]\npattern = \"*\"\nformat = \"responses\"\n",
        None,
    );
    fixture.configure_model_blocking("mock/m1");
    let output = fixture.run_lh(&["exec", "--json", "Look around"]);
    let answer = serde_json::from_slice(&output.stdout).unwrap_or_default();
    let paths = server.captured_paths();
    let format_of = |path: &String| path.rsplit('/').next().unwrap_or_default().to_owned();
    (paths.iter().map(format_of).collect(), answer)
}

#[test]
fn a_model_without_responses_goes_on_with_chat_completions() {
    for (name, refused) in [
        ("no-responses-endpoint", refusal(404, "page not found")),
        ("no-responses-model", refusal(400, "use chat completions")),
    ] {
        let look = MockTurnReply::ToolCall {
            call_id: "look".to_owned(),
            name: "find".to_owned(),
            args: json!({ "pattern": "*" }),
        };
        let done = MockTurnReply::Text {
            text: "looked around".to_owned(),
            delay_ms: 0,
        };
        let (paths, answer) = paths_and_answer(name, vec![refused, look, done]);
        assert_eq!(paths, ["responses", "completions", "completions"]);
        assert_eq!(answer["final_text"], "looked around");
    }
}

#[test]
fn a_refused_key_is_not_tried_with_another_format() {
    let (paths, _) = paths_and_answer("refused-key", vec![refusal(401, "wrong key")]);
    assert_eq!(paths, ["responses"]);
}
