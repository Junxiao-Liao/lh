use std::fs;

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

const PRINTED_BYTES: u64 = 20 * 1024 * 1024;

#[test]
fn a_long_command_output_is_saved_whole() {
    let fixture = TestFixture::new("whole-output");
    fixture.suppress_official_extensions();
    let command = if cfg!(windows) {
        "1..20480 | ForEach-Object { [Console]::Out.Write('A' * 1024) }".to_owned()
    } else {
        format!("yes AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA | head -c {PRINTED_BYTES}")
    };
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "huge-bash".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": command, "timeout": 30 }),
            },
            MockTurnReply::Text {
                text: "saved".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let output = fixture.run_exec(&["--json", "--allow-mutations", "print a lot"]);
    let session_id = serde_json::from_slice::<Value>(&output.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let saved: Vec<u64> = fs::read_dir(fixture.session_output_dir(&session_id))
        .unwrap()
        .map(|entry| entry.unwrap().metadata().unwrap().len())
        .collect();
    assert_eq!(saved, [PRINTED_BYTES]);
}
