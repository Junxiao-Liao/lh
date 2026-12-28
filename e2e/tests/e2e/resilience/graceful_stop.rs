use std::{
    process::Stdio,
    time::{Duration, Instant},
};

use lh_e2e::fixtures::TestFixture;
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use lh_e2e::process::{ChildGuard, wait_for_pid_file, wait_for_pids_gone};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use serde_json::{Value, json};

const CLEANS_UP_COMMAND: &str =
    "trap 'echo cleaned > cleaned.txt; exit 0' TERM; echo $$ > command.pid; sleep 300 & wait";
const IGNORES_REQUEST_COMMAND: &str =
    "trap '' TERM; echo $$ > command.pid; while true; do sleep 1; done";

fn start_server(arguments: Value) -> MockLlmServer {
    MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "graceful-call".to_owned(),
            name: "bash".to_owned(),
            args: arguments,
        },
        MockTurnReply::Text {
            text: "command stopped".to_owned(),
            delay_ms: 0,
        },
    ])
}

fn interrupt_running_command(fixture: &TestFixture, server: &MockLlmServer) -> Duration {
    fixture.configured_mock_server(&server.base_url());
    let mut command = fixture.command(&["exec", "--json", "--allow-mutations", "run it"]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let mut lh = ChildGuard::spawn(command).unwrap();
    let pid = wait_for_pid_file(&fixture.root.join("command.pid"), Duration::from_secs(10));
    let interrupted = Instant::now();
    kill(
        Pid::from_raw(i32::try_from(lh.id()).unwrap()),
        Signal::SIGINT,
    )
    .unwrap();
    lh.wait().unwrap();
    wait_for_pids_gone(&[pid], Duration::from_secs(1));
    interrupted.elapsed()
}

#[test]
fn interrupted_command_can_clean_up_before_it_stops() {
    let fixture = TestFixture::new("graceful-interrupt");
    let server = start_server(json!({ "command": CLEANS_UP_COMMAND }));
    let elapsed = interrupt_running_command(&fixture, &server);
    assert!(
        fixture.root.join("cleaned.txt").exists(),
        "the command was killed without a chance to clean up"
    );
    assert!(elapsed < Duration::from_secs(2), "took {elapsed:?}");
}

#[test]
fn command_that_ignores_the_exit_request_is_killed_after_two_seconds() {
    let fixture = TestFixture::new("graceful-ignored");
    let server = start_server(json!({ "command": IGNORES_REQUEST_COMMAND }));
    let elapsed = interrupt_running_command(&fixture, &server);
    assert!(
        (Duration::from_millis(1900)..Duration::from_secs(5)).contains(&elapsed),
        "took {elapsed:?}"
    );
}

#[test]
fn command_that_times_out_can_clean_up_before_it_stops() {
    let fixture = TestFixture::new("graceful-timeout");
    let server = start_server(json!({ "command": CLEANS_UP_COMMAND, "timeout": 1 }));
    fixture.configured_mock_server(&server.base_url());
    fixture.run_exec(&["--json", "--allow-mutations", "run it"]);
    let output = tool_output(&server, "graceful-call");
    assert!(output.contains("timed out"), "{output}");
    assert!(
        fixture.root.join("cleaned.txt").exists(),
        "the command was killed without a chance to clean up"
    );
}
