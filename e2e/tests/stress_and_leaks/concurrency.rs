use std::{thread, time::Duration};

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::process::ChildGuard;

use super::{assert_successful_json, configure_mock, exec_command, run_exec_command};

#[test]
fn stress_exclusive_lease_policy_survives_concurrent_exec_contention() {
    let fixture = TestFixture::new("exclusive-lease-contention");
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "concurrency complete".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    configure_mock(&fixture, &server);
    let outputs = thread::scope(|scope| {
        let mut handles = Vec::new();
        for index in 0..8 {
            let fixture = &fixture;
            handles.push(scope.spawn(move || {
                run_exec_command(exec_command(
                    fixture,
                    "exclusive",
                    &format!("concurrent lease write {index}"),
                ))
            }));
        }
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(outputs.len(), 8);
    for output in &outputs {
        let json = assert_successful_json(output);
        assert_eq!(json["status"], "completed", "exec json: {json}");
    }
    assert_eq!(
        fixture.project_config_value("model").as_deref(),
        Some("mock/m1")
    );
}

#[test]
fn stress_wal_policy_recovers_after_sigkill_during_active_turn() {
    let fixture = TestFixture::new("wal-kill-recovery");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Hold,
            MockTurnReply::Text {
                text: "fresh process recovered".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    configure_mock(&fixture, &server);
    let mut killed =
        ChildGuard::spawn(exec_command(&fixture, "wal", "hold this turn before kill")).unwrap();
    server.wait_for_request(Duration::from_secs(8));
    killed.kill().unwrap();
    let _ = killed.wait().unwrap();
    drop(killed);

    let recovered_outputs = thread::scope(|scope| {
        let mut handles = Vec::new();
        for index in 0..8 {
            let fixture = &fixture;
            handles.push(scope.spawn(move || {
                run_exec_command(exec_command(
                    fixture,
                    "wal",
                    &format!("open and write after the killed process {index}"),
                ))
            }));
        }
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(recovered_outputs.len(), 8);
    for recovered in &recovered_outputs {
        let json = assert_successful_json(recovered);
        assert_eq!(json["status"], "completed", "recovery json: {json}");
    }
}
