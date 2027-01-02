use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

use lh_e2e::fixtures::query_strings;

use super::log_database::{
    ERRORS, fixture_with_replies, log_path, open_session, prompt, refusal, stop, text_reply,
    wait_for_rows,
};

type FileState = Vec<(String, u64, SystemTime)>;

#[tokio::test]
async fn nothing_is_written_while_the_program_is_idle() {
    let (fixture, _server) = fixture_with_replies("log-idle", vec![refusal("no")]).await;
    let (mut client, session_id) = open_session(&fixture).await;
    prompt(&mut client, &session_id, "go").await;
    wait_for_rows(&fixture, ERRORS, |rows| rows.len() == 1).await;
    tokio::time::sleep(Duration::from_secs(63)).await;
    let directory = log_path(&fixture).parent().unwrap().to_path_buf();
    let before = file_states(&directory);
    tokio::time::sleep(Duration::from_secs(65)).await;
    assert_eq!(file_states(&directory), before);
    stop(client).await;
}

fn file_states(directory: &Path) -> FileState {
    let mut states: FileState = fs::read_dir(directory)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let metadata = entry.metadata().unwrap();
            (
                entry.file_name().to_string_lossy().into_owned(),
                metadata.len(),
                metadata.modified().unwrap(),
            )
        })
        .collect();
    states.sort();
    states
}

#[tokio::test]
async fn several_programs_write_to_one_log() {
    const PROGRAMS: usize = 4;
    let replies = (0..PROGRAMS).map(|_| refusal("no")).collect();
    let (fixture, _server) = fixture_with_replies("log-several", replies).await;
    let mut programs = Vec::new();
    for _ in 0..PROGRAMS {
        programs.push(open_session(&fixture).await);
    }
    let asked = programs.into_iter().map(|(mut client, session_id)| {
        tokio::spawn(async move {
            prompt(&mut client, &session_id, "go").await;
            (client, session_id)
        })
    });
    let asked: Vec<_> = asked.collect();
    let mut clients = Vec::new();
    let mut expected = Vec::new();
    for program in asked {
        let (client, session_id) = program.await.unwrap();
        clients.push(client);
        expected.push(session_id);
    }
    expected.sort();
    let sessions = wait_for_rows(
        &fixture,
        "SELECT session_id FROM errors ORDER BY session_id",
        |rows| rows.len() == PROGRAMS,
    )
    .await;
    assert_eq!(sessions, expected);
    let runs = query_strings(
        &log_path(&fixture),
        "SELECT DISTINCT run_id || '|' || process_id FROM errors JOIN program_runs ON program_runs.id = run_id",
    )
    .await;
    assert_eq!(runs.len(), PROGRAMS, "{runs:?}");
    for client in clients {
        stop(client).await;
    }
}

#[tokio::test]
async fn a_deleted_log_is_made_again() {
    let (fixture, _server) = fixture_with_replies(
        "log-deleted",
        vec![
            text_reply("one", 0),
            refusal("before_deletion"),
            refusal("after_deletion"),
        ],
    )
    .await;
    fixture.run_exec(&["--json", "go"]);
    fs::remove_file(log_path(&fixture)).unwrap();
    let (mut client, session_id) = open_session(&fixture).await;
    prompt(&mut client, &session_id, "go").await;
    wait_for_rows(&fixture, ERRORS, |rows| rows.len() == 1).await;
    let runs = query_strings(&log_path(&fixture), "SELECT program FROM program_runs").await;
    assert_eq!(runs.len(), 1, "{runs:?}");

    tokio::time::sleep(Duration::from_secs(1)).await;
    remove_log(&log_path(&fixture));
    prompt(&mut client, &session_id, "go").await;
    let rows = wait_for_rows(&fixture, ERRORS, |rows| rows.len() == 1).await;
    assert!(rows[0].contains("after_deletion"), "{rows:?}");
    stop(client).await;
}

fn remove_log(log: &Path) {
    for entry in fs::read_dir(log.parent().unwrap()).unwrap() {
        let path = entry.unwrap().path();
        if path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("log.db")
        {
            fs::remove_file(&path)
                .unwrap_or_else(|error| panic!("{} stays: {error}", path.display()));
        }
    }
}
