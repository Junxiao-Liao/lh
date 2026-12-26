use std::{fs, path::PathBuf};

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use serde_json::{Value, json};

const MIB: u64 = 1024 * 1024;

fn saved_output_of(fixture: &TestFixture, command: &str) -> PathBuf {
    fixture.suppress_official_extensions();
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

    let saved: Vec<PathBuf> = fs::read_dir(fixture.session_output_dir(&session_id))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(saved.len(), 1, "{saved:?}");
    saved.into_iter().next().unwrap()
}

#[test]
fn a_long_command_output_is_saved_whole() {
    let printed = 20 * MIB;
    let command = if cfg!(windows) {
        "1..20480 | ForEach-Object { [Console]::Out.Write('A' * 1024) }".to_owned()
    } else {
        format!("yes AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA | head -c {printed}")
    };
    let fixture = TestFixture::new("whole-output");
    let saved = saved_output_of(&fixture, &command);
    assert_eq!(fs::metadata(saved).unwrap().len(), printed);
}

#[cfg(unix)]
#[test]
fn a_command_without_an_end_fills_no_disk_and_its_last_line_is_saved() {
    use std::io::{Read, Seek, SeekFrom};

    let fixture = TestFixture::new("capped-output");
    let command = format!("head -c {} /dev/zero; echo LAST_LINE", 270 * MIB);
    let mut saved = fs::File::open(saved_output_of(&fixture, &command)).unwrap();
    let length = saved.metadata().unwrap().len();
    assert!(
        (257 * MIB..258 * MIB).contains(&length),
        "{length} bytes are saved"
    );
    let mut end = Vec::new();
    saved.seek(SeekFrom::Start(256 * MIB)).unwrap();
    saved.read_to_end(&mut end).unwrap();
    let end = String::from_utf8_lossy(&end);
    assert!(
        end.trim_start().starts_with("[13631498 bytes"),
        "{}",
        &end[..80]
    );
    assert!(end.ends_with("LAST_LINE\n"));
}
