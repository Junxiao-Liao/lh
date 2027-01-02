use std::fs;

use lh_e2e::fixtures::{days_ago_ms, execute_statements, query_strings};

use super::log_database::{
    ERRORS, fixture_with_replies, log_path, open_session, prompt, refusal, stop, text_reply,
    wait_for_rows,
};

const LARGEST_LOG_BYTES: u64 = 32 * 1024 * 1024;

#[tokio::test]
async fn the_oldest_rows_make_room_in_a_full_log() {
    let (fixture, _server) =
        fixture_with_replies("log-full", vec![text_reply("one", 0), refusal("newest")]).await;
    fixture.run_exec(&["--json", "go"]);
    let log = log_path(&fixture);
    let first_ms = days_ago_ms(2);
    let fill = format!(
        "INSERT INTO errors (run_id, component, event, message, first_at_ms, last_at_ms, times)
         WITH RECURSIVE number(value) AS (SELECT 1 UNION ALL SELECT value + 1 FROM number WHERE value < 50000)
         SELECT (SELECT id FROM program_runs), 'old', 'filler', printf('%0500d', value), {first_ms} + value, {first_ms} + value, 1 FROM number"
    );
    execute_statements(&log, &[&fill]).await;
    let filled = fs::metadata(&log).unwrap().len();
    assert!(
        filled > LARGEST_LOG_BYTES / 10 * 9 && filled <= LARGEST_LOG_BYTES,
        "{filled} bytes"
    );

    let (mut client, session_id) = open_session(&fixture).await;
    prompt(&mut client, &session_id, "go").await;
    let newest = wait_for_rows(
        &fixture,
        "SELECT message FROM errors WHERE component <> 'old'",
        |rows| rows.len() == 1,
    )
    .await;
    assert!(newest[0].contains("newest"), "{newest:?}");
    stop(client).await;
    let bounds = query_strings(
        &log,
        &format!(
            "SELECT (count(*) BETWEEN 30000 AND 49000) || '|' || (min(last_at_ms) > {first_ms} + 1) || '|' || (max(last_at_ms) = {first_ms} + 50000) FROM errors WHERE component = 'old'"
        ),
    )
    .await;
    assert_eq!(bounds, ["1|1|1"]);
    let size = fs::metadata(&log).unwrap().len();
    assert!(size <= LARGEST_LOG_BYTES, "{size} bytes");
}

#[tokio::test]
async fn rows_older_than_thirty_days_are_removed() {
    let (fixture, _server) =
        fixture_with_replies("log-expired", vec![refusal("old"), refusal("new")]).await;
    let (mut client, session_id) = open_session(&fixture).await;
    prompt(&mut client, &session_id, "go").await;
    wait_for_rows(&fixture, ERRORS, |rows| rows.len() == 1).await;
    stop(client).await;
    let log = log_path(&fixture);
    let old_ms = days_ago_ms(40);
    execute_statements(
        &log,
        &[
            &format!("UPDATE program_runs SET started_at_ms = {old_ms}, ended_at_ms = {old_ms}"),
            &format!("UPDATE errors SET first_at_ms = {old_ms}, last_at_ms = {old_ms}"),
            &format!("UPDATE hourly_timings SET hour_start_ms = {old_ms}"),
        ],
    )
    .await;

    let (mut client, session_id) = open_session(&fixture).await;
    prompt(&mut client, &session_id, "go").await;
    let rows = wait_for_rows(&fixture, ERRORS, |rows| {
        rows.len() == 1 && rows[0].contains("new")
    })
    .await;
    assert!(!rows[0].contains("old"), "{rows:?}");
    stop(client).await;
    let runs = query_strings(
        &log,
        &format!("SELECT CAST(started_at_ms > {old_ms} AS TEXT) FROM program_runs"),
    )
    .await;
    assert_eq!(runs, ["1"]);
}
