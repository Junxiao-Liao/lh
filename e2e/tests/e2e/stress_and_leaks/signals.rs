#[cfg(unix)]
use std::{
    process::Stdio,
    time::{Duration, Instant},
};

#[cfg(unix)]
use lh_e2e::fixtures::TestFixture;
#[cfg(unix)]
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
#[cfg(unix)]
use lh_e2e::process::{
    ChildGuard, descendant_pids, pid_exists, wait_for_pid_file, wait_for_pids_gone,
};
#[cfg(unix)]
use serde_json::json;

#[cfg(unix)]
use super::configure_mock;

#[cfg(unix)]
fn assert_nested_cancel_reaps_process_tree(
    tag: &str,
    signal: nix::sys::signal::Signal,
    signal_count: usize,
) {
    let fixture = TestFixture::new(tag);
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "nested_bash".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": "sh -c 'sleep 30 & echo $! > sleeper.pid; wait'" }),
            },
            MockTurnReply::Text {
                text: "unreachable after cancellation".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    configure_mock(&fixture, &server);
    let mut command = fixture.command(&["exec", "--json", "--allow-mutations", "run nested sleep"]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let mut child = ChildGuard::spawn(command).unwrap();
    let root_pid = child.id();
    let sleeper = wait_for_pid_file(&fixture.root.join("sleeper.pid"), Duration::from_secs(8));
    let descendants = descendant_pids(root_pid);
    assert!(
        descendants.contains(&sleeper) && pid_exists(sleeper),
        "nested sleep {sleeper} is not a running descendant: {descendants:?}"
    );
    for _ in 0..signal_count {
        nix::sys::signal::kill(nix::unistd::Pid::from_raw(root_pid as i32), signal).unwrap();
    }
    let wait_started = Instant::now();
    let status = child.wait().unwrap();
    assert!(
        wait_started.elapsed() < Duration::from_secs(5),
        "lh did not exit promptly after {signal}: {status:?}"
    );
    wait_for_pids_gone(&descendants, Duration::from_secs(5));
    assert!(
        descendant_pids(root_pid).is_empty(),
        "lh process tree still has descendants after cancellation"
    );
}

#[cfg(unix)]
#[test]
fn stress_interrupting_exec_reaps_nested_bash_process_tree() {
    use nix::sys::signal::Signal;
    assert_nested_cancel_reaps_process_tree("cancel-sigint", Signal::SIGINT, 1);
    assert_nested_cancel_reaps_process_tree("cancel-repeat-sigint", Signal::SIGINT, 2);
    assert_nested_cancel_reaps_process_tree("cancel-sigterm", Signal::SIGTERM, 1);
}
