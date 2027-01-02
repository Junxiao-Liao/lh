use std::{fs, path::Path, time::Duration};

use lh_e2e::{
    fixtures::{TestFixture, query_strings},
    mock_llm::MockTurnReply,
};
use serde_json::{Value, json};

use super::log_database::{
    ERRORS, fixture_with_replies, log_path, open_session, prompt, refusal, stop, text_reply,
    wait_for_rows,
};

#[tokio::test]
async fn a_run_stores_its_timings_and_nothing_of_the_conversation() {
    let (fixture, _server) = fixture_with_replies(
        "log-contents",
        vec![
            MockTurnReply::ToolCall {
                call_id: "private-call".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": "printf private-%s result", "description": "private-note" }),
            },
            text_reply("private-answer", 0),
        ],
    )
    .await;
    fixture.run_exec(&["--json", "--allow-mutations", "private-question"]);
    let log = log_path(&fixture);

    let runs = query_strings(
        &log,
        "SELECT program || '|' || version || '|' || (process_id > 0) || '|' || (ended_at_ms >= started_at_ms) || '|' || dropped_records FROM program_runs",
    )
    .await;
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert!(
        runs[0].starts_with("lh|") && runs[0].ends_with("|1|1|0"),
        "{runs:?}"
    );
    let timings = query_strings(
        &log,
        "SELECT operation || '|' || times || '|' || failures FROM hourly_timings WHERE total_us >= longest_us AND longest_us > 0 AND hour_start_ms % 3600000 = 0",
    )
    .await;
    for expected in [
        "program_start|1|0",
        "turn|1|0",
        "model_request|3|0",
        "tool_call|1|0",
    ] {
        assert!(timings.iter().any(|row| row == expected), "{timings:?}");
    }
    for operation in ["context_assembly|", "session_write|"] {
        assert!(
            timings.iter().any(|row| row.starts_with(operation)),
            "{timings:?}"
        );
    }
    assert_eq!(query_strings(&log, ERRORS).await, Vec::<String>::new());
    let stored = text_of_log_files(&log);
    assert!(!stored.contains("private"), "the log holds private text");
}

fn text_of_log_files(log: &Path) -> String {
    fs::read_dir(log.parent().unwrap())
        .unwrap()
        .map(|entry| fs::read(entry.unwrap().path()).unwrap())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .collect()
}

#[tokio::test]
async fn repeated_errors_are_one_row_without_secrets_or_private_text() {
    let secret = "sk-ant-api03-abcdefghijklmnop";
    let (fixture, _server) = fixture_with_replies(
        "log-errors",
        vec![refusal(secret), refusal(secret), refusal("something_else")],
    )
    .await;
    let (mut client, session_id) = open_session(&fixture).await;
    for _ in 0..3 {
        prompt(&mut client, &session_id, "go").await;
    }
    let rows = wait_for_rows(&fixture, ERRORS, |rows| rows.len() == 2).await;
    assert!(
        rows[0].starts_with("model_request|turn|") && rows[0].ends_with("|2"),
        "{rows:?}"
    );
    assert!(
        rows[1].ends_with("invalid request: HTTP 400 something_else|1"),
        "{rows:?}"
    );
    assert!(rows[0].contains("[REDACTED]"), "{rows:?}");

    let log = log_path(&fixture);
    let origins = query_strings(
        &log,
        "SELECT session_id || '|' || details FROM errors WHERE last_at_ms >= first_at_ms",
    )
    .await;
    assert_eq!(origins.len(), 2, "{origins:?}");
    for origin in origins {
        let (session, details) = origin.split_once('|').unwrap();
        let details: Value = serde_json::from_str(details).unwrap();
        assert_eq!(session, session_id);
        assert_eq!(details["model"], "mock/m1", "{details}");
    }
    let stored = text_of_log_files(&log);
    assert!(!stored.contains(secret), "the log holds the secret");
    assert!(!stored.contains("private"), "the log holds private text");
    stop(client).await;
}

#[tokio::test]
async fn an_error_of_an_extension_keeps_its_place_and_not_its_text() {
    let (fixture, _server) =
        fixture_with_replies("log-extension", vec![text_reply("done", 0)]).await;
    let extension = fixture.write_extension(
        "failing-hook",
        "name = \"failing\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"hook\"]\n",
        "register_hook(\"turn-start\", function()\n    error(\"private text\")\nend)\n",
    );
    fixture.run_exec(&["--json", "--ext", extension.to_str().unwrap(), "go"]);
    let log = log_path(&fixture);
    assert_eq!(
        query_strings(&log, ERRORS).await,
        ["extension|hook|handler failed main.lua:2|1"]
    );
    let stored = text_of_log_files(&log);
    assert!(!stored.contains("private"), "the log holds private text");
}

#[tokio::test]
async fn a_cancelled_turn_is_not_a_failure() {
    let (fixture, server) = fixture_with_replies("log-cancelled", vec![MockTurnReply::Hold]).await;
    let (mut client, session_id) = open_session(&fixture).await;
    let asked = client
        .begin_call(
            "session/prompt",
            json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": "go" }] }),
        )
        .await;
    server
        .wait_for_requests_async(1, Duration::from_secs(10))
        .await;
    client
        .notify("session/cancel", json!({ "sessionId": session_id }))
        .await;
    let answer = client
        .wait_response(asked, Duration::from_secs(10), |_, _| json!({}))
        .await;
    assert_eq!(answer["result"]["stopReason"], "cancelled", "{answer}");
    stop(client).await;
    let log = log_path(&fixture);
    assert_eq!(
        query_strings(
            &log,
            "SELECT times || '|' || failures FROM hourly_timings WHERE operation = 'turn'",
        )
        .await,
        ["1|0"]
    );
    assert_eq!(query_strings(&log, ERRORS).await, Vec::<String>::new());
}

#[tokio::test]
async fn a_slow_write_of_the_session_is_kept_with_its_session() {
    let (fixture, server) =
        fixture_with_replies("log-slow", vec![text_reply("slow answer", 700)]).await;
    let (mut client, session_id) = open_session(&fixture).await;
    let database = fixture.session_db(&session_id);
    let holder = tokio::spawn(async move {
        server
            .wait_for_requests_async(1, Duration::from_secs(10))
            .await;
        let connection = rusqlite::Connection::open(&database).unwrap();
        connection.execute_batch("BEGIN IMMEDIATE").unwrap();
        tokio::time::sleep(Duration::from_millis(2500)).await;
        connection.execute_batch("ROLLBACK").unwrap();
    });
    let answer = prompt(&mut client, &session_id, "go").await;
    holder.await.unwrap();
    assert_eq!(answer["result"]["stopReason"], "end_turn", "{answer}");
    stop(client).await;
    let rows = query_strings(
        &log_path(&fixture),
        "SELECT operation || '|' || coalesce(subject, '') || '|' || session_id || '|' || failed || '|' || (duration_ms BETWEEN 500 AND 10000) FROM slow_operations",
    )
    .await;
    assert!(
        rows.contains(&format!("session_write||{session_id}|0|1")),
        "{rows:?}"
    );
}

#[test]
fn commands_without_a_session_do_not_create_the_log() {
    let fixture = TestFixture::new("log-commands");
    for args in [
        ["--version"].as_slice(),
        &["--help"],
        &["storage", "status"],
    ] {
        let output = fixture.run_lh(args);
        assert!(output.status.success(), "{args:?}: {output:?}");
    }
    assert!(!log_path(&fixture).exists());
}

#[cfg(unix)]
#[tokio::test]
async fn only_the_user_can_read_the_log() {
    use std::os::unix::fs::PermissionsExt;

    let (fixture, _server) = fixture_with_replies("log-private", vec![text_reply("done", 0)]).await;
    fixture.run_exec(&["--json", "go"]);
    let log = log_path(&fixture);
    for (path, expected) in [(log.as_path(), 0o600), (log.parent().unwrap(), 0o700)] {
        let mode = fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, expected, "{} has mode {mode:o}", path.display());
    }
}
