use std::{thread, time::Duration};

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::process::ChildGuard;

use super::{assert_successful_json, configure_mock, exec_command, run_exec_command};

#[test]
fn stress_eight_processes_share_one_project_and_user_database() {
    let fixture = TestFixture::new("shared-database-contention");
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
                run_exec_command(exec_command(fixture, &format!("concurrent write {index}")))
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
fn stress_databases_recover_after_sigkill_during_active_turn() {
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
        ChildGuard::spawn(exec_command(&fixture, "hold this turn before kill")).unwrap();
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
