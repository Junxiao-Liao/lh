use std::fs;

use lh_core::api::storage::MAX_BASH_SPOOL_BYTES;
use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

#[test]
fn runaway_bash_output_is_capped_at_sixteen_mib_with_truncation_marker() {
    let fixture = TestFixture::new("spool-cap-16mib");
    fixture.suppress_official_extensions();
    let command = if cfg!(windows) {
        "1..20480 | ForEach-Object { [Console]::Out.Write('A' * 1024) }"
    } else {
        "yes AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA | head -c 20971520"
    };
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "huge-bash".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": command, "timeout": 30 }),
            },
            MockTurnReply::Text {
                text: "bounded spool complete".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let output = fixture.run_exec(&["--json", "--allow-mutations", "runaway stdout test"]);
    let session_id = serde_json::from_slice::<Value>(&output.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned();

    let output_dir = fixture.session_output_dir(&session_id);
    let files: Vec<_> = fs::read_dir(&output_dir)
        .unwrap_or_else(|e| panic!("missing spool dir {}: {e}", output_dir.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .is_some_and(|ext| ext == "log" || ext == "out")
        })
        .collect();
    assert!(
        !files.is_empty(),
        "expected spool file under {}",
        output_dir.display()
    );
    for file in &files {
        let len = fs::metadata(file).unwrap().len();
        assert!(
            len <= MAX_BASH_SPOOL_BYTES + 1024,
            "spool {} exceeded cap: {len} bytes (cap {MAX_BASH_SPOOL_BYTES})",
            file.display()
        );
    }
    let tail = String::from_utf8_lossy(&fs::read(&files[0]).unwrap()).into_owned();
    assert!(
        tail.contains("[output truncated at"),
        "expected truncation marker in bounded spool file"
    );
}
