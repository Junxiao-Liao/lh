use std::{fs, path::Path, time::Duration};

use lh_e2e::{
    fixtures::{TestFixture, query_i64s, query_strings},
    mock_llm::{MockLlmServer, MockTurnReply},
    pty::{Pty, wait_for, wait_for_screen},
};
use serde_json::{Value, json};

const IS_AVAILABLE: bool = cfg!(any(target_os = "linux", target_os = "macos"));
const UNAVAILABLE: &str = "CPU profiles are not available on Windows";
const PROMPT: &str = "SECRET_PROMPT_TEXT";

#[tokio::test]
async fn exec_records_a_cpu_profile_of_the_run() {
    let file_reads = (0..40).map(|number| MockTurnReply::ToolCall {
        call_id: format!("call-{number}"),
        name: "read".to_owned(),
        args: json!({ "path": "long.txt" }),
    });
    let (fixture, _server) = fixture_with_replies(
        "cpu-profile-exec",
        std::iter::once(answer())
            .chain(file_reads)
            .chain([answer()])
            .collect(),
    );
    fs::write(
        fixture.root.join("long.txt"),
        "one line of text\n".repeat(1500),
    )
    .unwrap();
    fixture.run_exec(&["--json", PROMPT]);
    let log = fixture.roots().log_database();
    assert_eq!(profile_count(&log).await, 0);
    assert_eq!(temporary_files(&fixture), Vec::<String>::new());

    let output = fixture.run_exec_raw(&["--json", "--cpu-profile", "60", PROMPT], None, &[]);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    if !IS_AVAILABLE {
        assert_eq!(output.status.code(), Some(2), "{errors}");
        let answer = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(answer.contains(UNAVAILABLE), "{answer}");
        return;
    }
    assert!(output.status.success(), "{errors}");
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(answer["final_text"], "done");
    let profiles = query_strings(
        &log,
        "SELECT id || '|' || samples || '|' || duration_ms || '|' || samples_per_second FROM cpu_profiles",
    )
    .await;
    let [profile] = profiles.as_slice() else {
        panic!("{profiles:?}");
    };
    let numbers: Vec<u64> = profile
        .split('|')
        .map(|number| number.parse().unwrap())
        .collect();
    let [id, samples, duration_ms, samples_per_second] = numbers[..] else {
        panic!("{profile}");
    };
    assert!(
        errors.contains(&format!(
            "CPU profile {id} ({samples} samples) saved in {}",
            log.display()
        )),
        "{errors}"
    );
    assert!(samples > 0 && duration_ms < 50_000, "{profile}");
    assert!((50..=200).contains(&samples_per_second), "{profile}");
    let stacks = query_strings(&log, "SELECT stacks FROM cpu_profiles")
        .await
        .remove(0);
    assert_eq!(samples_in(&stacks), samples, "{stacks}");
    assert!(stacks.contains("lh_cli::exec::run"), "{stacks}");
    assert!(!stacks.contains(PROMPT), "{stacks}");
    assert_eq!(temporary_files(&fixture), Vec::<String>::new());
}

#[test]
fn exec_refuses_a_wrong_length_of_the_profile() {
    let (fixture, _server) = fixture_with_answers("cpu-profile-length", 0);
    for length in ["0", "301", "soon"] {
        let output = fixture.run_exec_raw(&["--cpu-profile", length, PROMPT], None, &[]);
        let errors = String::from_utf8_lossy(&output.stderr).into_owned();
        assert_eq!(output.status.code(), Some(2), "{errors}");
        assert!(
            errors.contains(&format!(
                "--cpu-profile: {length} is not a number of seconds from 1 to 300"
            )),
            "{errors}"
        );
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn the_last_ten_profiles_are_kept() {
    let (fixture, _server) = fixture_with_answers("cpu-profile-kept", 2);
    fixture.run_exec(&[PROMPT]);
    let log = fixture.roots().log_database();
    let older: Vec<String> = (1..=12)
        .map(|id| {
            format!(
                "INSERT INTO cpu_profiles (id, run_id, started_at_ms, duration_ms, samples_per_second, samples, stacks) \
                 SELECT {id}, id, started_at_ms, 1, 99, 1, 'thread;main 1' FROM program_runs"
            )
        })
        .collect();
    lh_e2e::fixtures::execute_statements(
        &log,
        &older.iter().map(String::as_str).collect::<Vec<_>>(),
    )
    .await;
    fixture.run_exec(&["--cpu-profile", "60", PROMPT]);
    assert_eq!(
        query_i64s(&log, "SELECT id FROM cpu_profiles ORDER BY id").await,
        (4..=13).collect::<Vec<_>>()
    );
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn a_locked_log_does_not_fail_the_profiled_run() {
    let (fixture, _server) = fixture_with_answers("cpu-profile-locked", 2);
    fixture.run_exec(&[PROMPT]);
    let log = rusqlite::Connection::open(fixture.roots().log_database()).unwrap();
    log.execute_batch("BEGIN IMMEDIATE").unwrap();
    let output = fixture.run_exec_raw(&["--cpu-profile", "60", PROMPT], None, &[]);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{errors}");
    assert!(
        errors.contains("could not save the CPU profile in"),
        "{errors}"
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "done");
}

#[tokio::test]
async fn the_terminal_app_records_cpu_profiles_on_request() {
    let (fixture, _server) = fixture_with_answers("cpu-profile-tui", 1);
    let mut pty = fixture.open_workspace();
    pty.write("/profile 301\r").unwrap();
    wait_for(&mut pty, "301 is not a number of seconds from 1 to 300");
    clear_composer(&mut pty);
    if !IS_AVAILABLE {
        pty.write("/profile\r").unwrap();
        wait_for(&mut pty, UNAVAILABLE);
        return;
    }

    pty.write("/profile 2\r").unwrap();
    wait_for(&mut pty, "recording a CPU profile for 2s");
    pty.write("hello\r").unwrap();
    wait_for(&mut pty, "done");
    wait_for_screen(
        &mut pty,
        |screen| screen.contains("CPU profile 1 (") && screen.contains("log.db"),
        "the saved profile",
    );

    pty.write("/profile\r").unwrap();
    wait_for(&mut pty, "recording a CPU profile for 30s");
    pty.write("/profile 5\r").unwrap();
    wait_for(&mut pty, "a CPU profile is already running");
    pty.write("\x03").unwrap();
    pty.write("\x03").unwrap();
    let status = pty.wait_for_exit(Duration::from_secs(20)).unwrap();
    assert!(status.success(), "lh ended with {status:?}");
    let log = fixture.roots().log_database();
    let durations = query_i64s(&log, "SELECT duration_ms FROM cpu_profiles ORDER BY id").await;
    assert!(
        matches!(durations[..], [first, second] if (2000..10_000).contains(&first) && second < 28_000),
        "{durations:?}"
    );
    assert_eq!(temporary_files(&fixture), Vec::<String>::new());
}

fn fixture_with_answers(tag: &str, answers: usize) -> (TestFixture, MockLlmServer) {
    fixture_with_replies(tag, (0..answers).map(|_| answer()).collect())
}

fn answer() -> MockTurnReply {
    MockTurnReply::Text {
        text: "done".to_owned(),
        delay_ms: 0,
    }
}

fn fixture_with_replies(tag: &str, replies: Vec<MockTurnReply>) -> (TestFixture, MockLlmServer) {
    let server = MockLlmServer::start_texts(replies);
    let fixture = TestFixture::new(tag);
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    (fixture, server)
}

fn clear_composer(pty: &mut Pty) {
    pty.write(&"\x7f".repeat("/profile 301".len())).unwrap();
    wait_for_screen(
        pty,
        |screen| !screen.contains("/profile 301"),
        "an empty input field",
    );
}

async fn profile_count(log: &Path) -> i64 {
    query_i64s(log, "SELECT COUNT(*) FROM cpu_profiles").await[0]
}

fn samples_in(stacks: &str) -> u64 {
    stacks
        .lines()
        .map(|line| line.rsplit(' ').next().unwrap().parse::<u64>().unwrap())
        .sum()
}

fn temporary_files(fixture: &TestFixture) -> Vec<String> {
    fs::read_dir(fixture.roots().staging_dir())
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}
