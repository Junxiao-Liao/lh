use std::collections::BTreeSet;

use lh_e2e::{
    fixtures::{TestFixture, days_ago_ms, execute_statements, hours_ago_ms},
    mock_llm::{MockLlmServer, MockTurnReply},
};

fn lh_stdout(fixture: &TestFixture, args: &[&str]) -> String {
    let output = fixture.run_lh(args);
    assert!(
        output.status.success(),
        "lh {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

async fn limit_age_to_90_days(fixture: &TestFixture) {
    fixture
        .configure_key_async("storage.max_session_age_days", "90")
        .await;
}

fn ids(expected: &[&str]) -> BTreeSet<String> {
    expected.iter().map(|id| (*id).to_owned()).collect()
}

#[tokio::test]
async fn subagent_sessions_never_push_user_sessions_out_of_the_limit() {
    let fixture = TestFixture::new("retention-children");
    fixture
        .configure_key_async("storage.max_sessions_per_project", "2")
        .await;
    fixture.seed_session("s-newest", days_ago_ms(1)).await;
    fixture.seed_session("s-older", days_ago_ms(10)).await;
    fixture.seed_session("s-oldest", days_ago_ms(20)).await;
    for child in ["s-newest-child-1", "s-newest-child-2", "s-newest-child-3"] {
        fixture
            .seed_child_session(child, "s-newest", hours_ago_ms(1))
            .await;
    }
    fixture
        .seed_child_session("s-oldest-child", "s-oldest", days_ago_ms(20))
        .await;
    fixture
        .seed_child_session("s-orphan-child", "s-already-removed", hours_ago_ms(1))
        .await;
    let stored = fixture.session_ids();

    let preview = lh_stdout(&fixture, &["storage", "prune", "--dry-run"]);
    assert!(
        preview.contains("would free ") && preview.contains(": sessions 1, subagent sessions 2"),
        "preview:\n{preview}"
    );
    assert_eq!(fixture.session_ids(), stored, "a dry run removes nothing");

    let pruned = lh_stdout(&fixture, &["storage", "prune"]);
    assert!(
        pruned.contains(": sessions 1, subagent sessions 2"),
        "pruned:\n{pruned}"
    );
    assert_eq!(
        fixture.session_ids(),
        ids(&[
            "s-newest",
            "s-newest-child-1",
            "s-newest-child-2",
            "s-newest-child-3",
            "s-older",
        ]),
        "the newest two user sessions stay with their subagent sessions"
    );
}

#[tokio::test]
async fn recent_subagent_work_keeps_the_whole_old_conversation() {
    let fixture = TestFixture::new("retention-recent-child");
    limit_age_to_90_days(&fixture).await;
    fixture.seed_session("s-kept", days_ago_ms(100)).await;
    fixture
        .seed_child_session("s-kept-recent-child", "s-kept", days_ago_ms(2))
        .await;
    fixture
        .seed_child_session("s-kept-old-child", "s-kept", days_ago_ms(100))
        .await;
    fixture.seed_session("s-expired", days_ago_ms(100)).await;
    fixture
        .seed_child_session("s-expired-child", "s-expired", days_ago_ms(95))
        .await;

    let pruned = lh_stdout(&fixture, &["storage", "prune"]);
    assert!(
        pruned.contains(": sessions 1, subagent sessions 1"),
        "pruned:\n{pruned}"
    );
    assert_eq!(
        fixture.session_ids(),
        ids(&["s-kept", "s-kept-old-child", "s-kept-recent-child"])
    );
}

#[tokio::test]
async fn storage_status_counts_subagent_sessions_apart_from_user_sessions() {
    let fixture = TestFixture::new("retention-status");
    fixture.ensure_databases_initialized_async().await;
    fixture.seed_session("s-first", days_ago_ms(2)).await;
    fixture.seed_session("s-second", days_ago_ms(1)).await;
    for child in ["s-first-child-1", "s-first-child-2", "s-first-child-3"] {
        fixture
            .seed_child_session(child, "s-first", days_ago_ms(2))
            .await;
    }

    let status = lh_stdout(&fixture, &["storage", "status"]);
    assert!(
        status.contains("sessions 2, subagent sessions 3"),
        "status:\n{status}"
    );
}

#[tokio::test]
async fn an_old_session_that_was_continued_today_is_kept() {
    let fixture = TestFixture::new("retention-continued");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        ["first answer", "answer today"]
            .map(|text| MockTurnReply::Text {
                text: text.to_owned(),
                delay_ms: 0,
            })
            .into(),
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    limit_age_to_90_days(&fixture).await;

    fixture.run_exec(&["--json", "start a long lived conversation"]);
    let session_id = fixture.only_session_id();
    fixture
        .set_session_last_used(&session_id, days_ago_ms(100))
        .await;
    fixture.run_exec(&["--json", "--session", &session_id, "and continue it today"]);

    lh_stdout(&fixture, &["storage", "prune"]);
    assert_eq!(
        fixture.session_ids(),
        ids(&[&session_id]),
        "a conversation in daily use must not expire by the day it was started"
    );

    fixture
        .set_session_last_used(&session_id, days_ago_ms(100))
        .await;
    lh_stdout(&fixture, &["storage", "prune"]);
    assert!(fixture.session_ids().is_empty());
}

#[tokio::test]
async fn a_session_whose_last_message_cannot_be_read_is_judged_by_its_file() {
    let fixture = TestFixture::new("retention-damaged");
    limit_age_to_90_days(&fixture).await;
    fixture.seed_session("s-damaged", days_ago_ms(100)).await;
    execute_statements(
        &fixture.session_db("s-damaged"),
        &["ALTER TABLE transcript_branch RENAME TO unreadable_branch"],
    )
    .await;

    lh_stdout(&fixture, &["storage", "prune"]);
    assert_eq!(
        fixture.session_ids(),
        ids(&["s-damaged"]),
        "a session written today must not expire by the day it was titled"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn without_a_limit_every_session_stays_and_only_the_oldest_output_goes() {
    const GIB: u64 = 1 << 30;
    let fixture = TestFixture::new("retention-no-limit");
    fixture.ensure_databases_initialized_async().await;
    fixture.seed_session("s-years-old", days_ago_ms(900)).await;
    for number in 0..120 {
        fixture
            .seed_session(&format!("s-{number}"), days_ago_ms(100 + number))
            .await;
    }
    let output = fixture.session_output_dir("s-years-old");
    std::fs::create_dir_all(&output).unwrap();
    let write_output = |name: &str, bytes: u64, age_days: i64| {
        let file = std::fs::File::create(output.join(name)).unwrap();
        file.set_len(bytes).unwrap();
        let age = std::time::Duration::from_millis(days_ago_ms(age_days) as u64);
        file.set_modified(std::time::UNIX_EPOCH + age).unwrap();
    };
    write_output("newer.log", 9 * GIB, 10);
    write_output("older.log", GIB / 2, 20);
    let stored = fixture.session_ids();

    assert_eq!(
        lh_stdout(&fixture, &["storage", "prune"]).trim(),
        "nothing to remove"
    );
    write_output("oldest.log", GIB, 30);
    let pruned = lh_stdout(&fixture, &["storage", "prune"]);
    assert!(pruned.contains(": command output files 1"), "{pruned}");
    assert!(!output.join("oldest.log").exists());
    assert!(output.join("older.log").exists() && output.join("newer.log").exists());
    assert_eq!(fixture.session_ids(), stored);
}
