use std::{
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::{TestFixture, isolated_env_pairs, isolated_env_removals};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::process::{ChildGuard, pid_exists, wait_for_pid_file, wait_for_pids_gone};
use lh_e2e::pty::{Pty, SpawnOptions, wait_for};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use serde_json::{Value, json};

const NESTED_SLEEP_COMMAND: &str = "sleep 300 & echo $! > sleeper.pid; wait";
const WAIT_FOR_FILE_COMMAND: &str =
    "echo $$ > waiting.pid; while [ ! -e finish ]; do sleep 0.1; done";
const RUN_IGNORING_HANGUP: &str = r#"trap '' HUP; exec "$0" "$@" > output.json 2> errors.txt"#;

fn start_server(final_text: &str) -> MockLlmServer {
    start_server_running(NESTED_SLEEP_COMMAND, final_text)
}

fn start_server_running(command: &str, final_text: &str) -> MockLlmServer {
    MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "orphan-call".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": command }),
            },
            MockTurnReply::Text {
                text: final_text.to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    )
}

fn sleeper_pid(fixture: &TestFixture) -> u32 {
    let pid = wait_for_pid_file(&fixture.root.join("sleeper.pid"), Duration::from_secs(10));
    assert!(
        pid_exists(pid),
        "the command's sleep process is not running"
    );
    pid
}

fn records_directory(fixture: &TestFixture) -> PathBuf {
    fixture.roots().state_dir().join("host-processes")
}

fn record_count(fixture: &TestFixture) -> usize {
    std::fs::read_dir(records_directory(fixture)).map_or(0, std::iter::Iterator::count)
}

fn wait_for_a_record(fixture: &TestFixture) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while record_count(fixture) == 0 {
        assert!(Instant::now() < deadline, "the command was never recorded");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn next_start_stops_commands_left_behind_by_a_killed_process() {
    let fixture = TestFixture::new("orphan-bash-cleanup");
    let server = start_server("recovered after orphan kill");
    fixture.configured_mock_server(&server.base_url());

    let mut command = fixture.command(&["exec", "--json", "--allow-mutations", "spawn sleep tool"]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let mut child = ChildGuard::spawn(command).unwrap();
    let sleeper = sleeper_pid(&fixture);
    wait_for_a_record(&fixture);
    child.kill().unwrap();
    let _ = child.wait().unwrap();
    assert!(
        pid_exists(sleeper),
        "the sleep process is expected to outlive SIGKILL until the next start"
    );

    let session_id = fixture.only_session_id();
    let recovered =
        fixture.run_exec(&["--json", "--session", &session_id, "recover dangling tool"]);
    wait_for_pids_gone(&[sleeper], Duration::from_secs(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&recovered.stdout).unwrap()["final_text"],
        "recovered after orphan kill"
    );
    assert_eq!(
        record_count(&fixture),
        0,
        "process records were left behind"
    );
}

#[test]
fn next_start_leaves_alone_a_process_that_reused_a_recorded_id() {
    let fixture = TestFixture::new("orphan-reused-id");
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "started".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.configured_mock_server(&server.base_url());
    let mut unrelated = Command::new("sleep");
    unrelated.arg("300");
    let mut unrelated = ChildGuard::spawn(unrelated).unwrap();
    let directory = records_directory(&fixture);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("stale.json"),
        json!({ "leader": unrelated.id(), "started_at_seconds": 1000, "session": null })
            .to_string(),
    )
    .unwrap();

    fixture.run_exec(&["--json", "start again"]);
    assert!(
        unrelated.try_wait().unwrap().is_none(),
        "an unrelated process was stopped because its id matched an old record"
    );
    assert_eq!(record_count(&fixture), 0, "the outdated record was kept");
}

fn assert_tui_signal_stops_running_command(tag: &str, signal: Signal) {
    let fixture = TestFixture::new(tag);
    let server = start_server("unreachable after the signal");
    fixture.configured_mock_server(&server.base_url());
    fixture.configure_scoped_value("approval.mode", "yolo", WriteScope::Project);
    let mut pty = fixture.spawn_tui(100, 32);
    wait_for(&mut pty, "Quick Start");
    pty.write("spawn sleep tool\r").unwrap();
    let sleeper = sleeper_pid(&fixture);
    let lh = i32::try_from(pty.process_id().unwrap()).unwrap();
    kill(Pid::from_raw(lh), signal).unwrap();
    pty.wait_for_exit(Duration::from_secs(8)).unwrap();
    wait_for_pids_gone(&[sleeper], Duration::from_secs(1));
    assert_eq!(
        record_count(&fixture),
        0,
        "process records were left behind"
    );
}

#[test]
fn closing_the_terminal_or_terminating_the_tui_stops_running_commands() {
    assert_tui_signal_stops_running_command("orphan-tui-sighup", Signal::SIGHUP);
    assert_tui_signal_stops_running_command("orphan-tui-sigterm", Signal::SIGTERM);
}

#[test]
fn run_started_with_nohup_survives_a_closed_terminal_that_is_still_its_input() {
    let fixture = TestFixture::new("nohup-terminal-input");
    let server = start_server_running(WAIT_FOR_FILE_COMMAND, "finished after the hangup");
    fixture.configured_mock_server(&server.base_url());
    let environment = isolated_env_pairs(&fixture.home);
    let environment: Vec<(&str, &str)> = environment
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let mut pty = Pty::spawn_with_options(
        "sh",
        &[
            "-c",
            RUN_IGNORING_HANGUP,
            lh_e2e::lh_bin(),
            "exec",
            "--json",
            "--allow-mutations",
            "wait for the file",
        ],
        &environment,
        &fixture.root,
        SpawnOptions {
            remove_envs: isolated_env_removals(),
            ..SpawnOptions::default()
        },
    )
    .unwrap();
    wait_for_pid_file(&fixture.root.join("waiting.pid"), Duration::from_secs(10));
    let lh = i32::try_from(pty.process_id().unwrap()).unwrap();
    kill(Pid::from_raw(lh), Signal::SIGHUP).unwrap();
    pty.read_for(Duration::from_millis(500));
    std::fs::write(fixture.root.join("finish"), "").unwrap();

    let status = pty.wait_for_exit(Duration::from_secs(10)).unwrap();
    let errors = std::fs::read_to_string(fixture.root.join("errors.txt")).unwrap();
    assert!(status.success(), "{status:?}: {errors}");
    let output = std::fs::read(fixture.root.join("output.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&output).unwrap()["final_text"],
        "finished after the hangup"
    );
}

#[tokio::test]
async fn terminating_the_acp_server_stops_running_commands() {
    let fixture = TestFixture::new("orphan-acp-sigterm");
    fixture.suppress_official_extensions();
    let server = start_server("unreachable after the signal");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_scoped_async("approval.mode", "yolo", WriteScope::Project)
        .await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    client
        .begin_call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "spawn sleep" }] }),
        )
        .await;
    let sleeper = sleeper_pid(&fixture);
    let lh = i32::try_from(client.child.id().unwrap()).unwrap();
    kill(Pid::from_raw(lh), Signal::SIGTERM).unwrap();
    tokio::time::timeout(Duration::from_secs(8), client.child.wait())
        .await
        .expect("lh acp did not stop after SIGTERM")
        .unwrap();
    wait_for_pids_gone(&[sleeper], Duration::from_secs(1));
    assert_eq!(
        record_count(&fixture),
        0,
        "process records were left behind"
    );
}
