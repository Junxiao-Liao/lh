use std::{fs, process::Output, time::Duration};

use lh_e2e::fixtures::{TestFixture, execute_statements, query_strings};

use super::log_database::{
    ERRORS, fixture_with_replies, log_path, open_session, prompt, refusal, stop, text_reply,
    wait_for_rows,
};

fn run_silently(fixture: &TestFixture) -> Output {
    let output = fixture.run_exec(&["--json", "go"]);
    let told = String::from_utf8_lossy(&output.stderr);
    assert!(!told.contains("log"), "{told}");
    output
}

#[tokio::test]
async fn a_log_folder_that_cannot_be_written_does_not_disturb_the_run() {
    let (fixture, _server) =
        fixture_with_replies("log-no-folder", vec![text_reply("done", 0), refusal("no")]).await;
    let log = log_path(&fixture);
    let folder = log.parent().unwrap();
    fs::create_dir_all(folder.parent().unwrap()).unwrap();
    if folder.is_dir() {
        fs::remove_dir_all(folder).unwrap();
    }
    fs::write(folder, "not a folder").unwrap();
    run_silently(&fixture);

    let (mut client, session_id) = open_session(&fixture).await;
    prompt(&mut client, &session_id, "go").await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(fs::read_to_string(folder).unwrap(), "not a folder");
    fs::remove_file(folder).unwrap();
    let rows = wait_for_rows(&fixture, ERRORS, |rows| rows.len() == 1).await;
    assert!(rows[0].ends_with("|1"), "{rows:?}");
    stop(client).await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_read_only_log_folder_does_not_disturb_the_run() {
    use std::os::unix::fs::PermissionsExt;

    let (fixture, _server) =
        fixture_with_replies("log-read-only", vec![text_reply("done", 0)]).await;
    let log = log_path(&fixture);
    let folder = log.parent().unwrap();
    fs::create_dir_all(folder).unwrap();
    fs::set_permissions(folder, fs::Permissions::from_mode(0o500)).unwrap();
    let permissions_do_not_matter = fs::write(folder.join("probe"), "").is_ok();
    run_silently(&fixture);
    let written = log.exists();
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        !written || permissions_do_not_matter,
        "{} was written",
        log.display()
    );
}

#[tokio::test]
async fn a_locked_log_is_written_after_the_lock_is_gone() {
    let (fixture, _server) = fixture_with_replies(
        "log-locked",
        vec![
            text_reply("one", 0),
            refusal("while_locked"),
            text_reply("two", 0),
        ],
    )
    .await;
    run_silently(&fixture);
    let connection = rusqlite::Connection::open(log_path(&fixture)).unwrap();
    connection.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (mut client, session_id) = open_session(&fixture).await;
    prompt(&mut client, &session_id, "go").await;
    let answer = prompt(&mut client, &session_id, "go").await;
    assert_eq!(answer["result"]["stopReason"], "end_turn", "{answer}");
    tokio::time::sleep(Duration::from_secs(1)).await;
    connection.execute_batch("ROLLBACK").unwrap();
    assert_eq!(
        query_strings(&log_path(&fixture), ERRORS).await,
        Vec::<String>::new()
    );
    let rows = wait_for_rows(&fixture, ERRORS, |rows| rows.len() == 1).await;
    assert!(
        rows[0].contains("while_locked") && rows[0].ends_with("|1"),
        "{rows:?}"
    );
    stop(client).await;
}

#[tokio::test]
async fn the_end_is_stored_after_a_short_wait_for_another_program() {
    let (fixture, _server) = fixture_with_replies("log-end-waits", vec![refusal("no")]).await;
    let (mut client, session_id) = open_session(&fixture).await;
    prompt(&mut client, &session_id, "go").await;
    wait_for_rows(&fixture, ERRORS, |rows| rows.len() == 1).await;
    let connection = rusqlite::Connection::open(log_path(&fixture)).unwrap();
    connection
        .busy_timeout(Duration::from_secs(5))
        .and_then(|()| connection.execute_batch("BEGIN IMMEDIATE"))
        .unwrap();
    client.close_stdin();
    tokio::time::sleep(Duration::from_millis(400)).await;
    connection.execute_batch("ROLLBACK").unwrap();
    stop(client).await;
    let without_end = query_strings(
        &log_path(&fixture),
        "SELECT id FROM program_runs WHERE ended_at_ms IS NULL",
    )
    .await;
    assert_eq!(without_end, Vec::<String>::new(), "the program has ended");
}

#[tokio::test]
async fn a_damaged_or_newer_log_is_left_alone() {
    let (fixture, _server) = fixture_with_replies(
        "log-unknown",
        ["one", "two", "three"]
            .map(|text| text_reply(text, 0))
            .into(),
    )
    .await;
    run_silently(&fixture);
    let log = log_path(&fixture);
    execute_statements(&log, &["PRAGMA user_version = 9999"]).await;
    run_silently(&fixture);
    let runs = query_strings(&log, "SELECT program FROM program_runs").await;
    assert_eq!(runs, ["lh"]);

    let damaged = "this is not a database ".repeat(500);
    fs::write(&log, &damaged).unwrap();
    run_silently(&fixture);
    assert!(
        fs::read_to_string(&log).is_ok_and(|text| text == damaged),
        "{} changed",
        log.display()
    );
}
