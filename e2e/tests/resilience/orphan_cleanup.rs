#[cfg(unix)]
use std::{process::Stdio, time::Duration};

#[cfg(unix)]
use lh_e2e::fixtures::TestFixture;
#[cfg(unix)]
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
#[cfg(unix)]
use lh_e2e::process::{ChildGuard, descendant_pids, wait_for_descendants, wait_for_pids_gone};
#[cfg(unix)]
use serde_json::{Value, json};

#[cfg(unix)]
#[test]
fn sigkill_mid_tool_reconciles_session_and_leaves_no_orphan_bash_children() {
    let fixture = TestFixture::new("orphan-bash-cleanup");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "orphan-call".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": "sh -c 'sleep 30 & wait'" }),
            },
            MockTurnReply::Text {
                text: "recovered after orphan kill".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");

    let mut command = fixture.command(&["exec", "--json", "--allow-mutations", "spawn sleep tool"]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = ChildGuard::spawn(command).unwrap();
    server.wait_for_requests(1, Duration::from_secs(5));
    let descendants = wait_for_descendants(child.id(), Duration::from_secs(8));
    assert!(!descendants.is_empty(), "bash descendant never spawned");
    child.kill().unwrap();
    let _ = child.wait().unwrap();
    wait_for_pids_gone(&descendants, Duration::from_secs(5));
    assert!(descendant_pids(child.id()).is_empty());

    let session_id = fixture.only_session_id();
    let recovered =
        fixture.run_exec(&["--json", "--session", &session_id, "recover dangling tool"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&recovered.stdout).unwrap()["final_text"],
        "recovered after orphan kill"
    );
}
