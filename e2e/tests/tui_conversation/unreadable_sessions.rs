use std::{
    fs,
    time::{Duration, SystemTime},
};

use lh_e2e::{
    fixtures::{TestFixture, days_ago_ms, execute_statements},
    pty::{line_containing, wait_for, wait_for_screen},
};
use serde_json::json;

async fn fixture_with_unreadable_sessions(tag: &str) -> TestFixture {
    let fixture = TestFixture::new(tag);
    fixture.install_mock_provider("http://127.0.0.1:9");
    fixture.configure_model("mock/m1").await;
    fixture.seed_session("s-good", days_ago_ms(3)).await;
    fixture.seed_session("s-newer", days_ago_ms(2)).await;
    execute_statements(
        &fixture.session_db("s-newer"),
        &[
            "ALTER TABLE session_metadata RENAME TO session_details",
            "PRAGMA user_version = 99",
        ],
    )
    .await;
    let an_hour_ago = SystemTime::now() - Duration::from_secs(3600);
    let newer = fixture.session_db("s-newer");
    for path in [newer.with_extension("db-wal"), newer] {
        if let Ok(file) = fs::File::options().write(true).open(path) {
            file.set_modified(an_hour_ago).unwrap();
        }
    }
    for id in ["s-damaged", "c-damaged"] {
        fs::write(
            fixture.session_db(id),
            "this is not a database ".repeat(1000),
        )
        .unwrap();
    }
    fs::write(fixture.session_db("s-empty"), "").unwrap();
    fixture
}

#[tokio::test]
async fn sessions_that_cannot_be_read_stay_in_the_list_with_the_reason() {
    let fixture = fixture_with_unreadable_sessions("unreadable-sessions").await;
    let mut pty = fixture.spawn_tui_with_args(&["resume"], &[], 120, 30);
    let list = wait_for(&mut pty, "lh › resume");
    let rows = list.matches(" ago").count() + list.matches("now").count();
    assert_eq!(rows, 3, "{list}");
    assert!(
        list.contains("cannot be read: made by a newer lh"),
        "{list}"
    );
    let damaged = line_containing(&list, "cannot be read: damaged").unwrap();
    assert!(damaged.contains("now"), "{list}");

    pty.write("damaged\r").unwrap();
    let refused = wait_for(&mut pty, "s-damaged cannot be read: damaged");
    assert!(refused.contains("lh › resume"), "{refused}");
    pty.write(&format!("{}s-good\r", "\x7f".repeat(7))).unwrap();
    wait_for_screen(
        &mut pty,
        |screen| !screen.contains("lh › resume"),
        "the readable session opens",
    );

    pty.kill();
    execute_statements(
        &fixture.project_config_db(),
        &["INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('edit.mode', 'telepathy', 7)"],
    )
    .await;
    let mut newest = fixture.spawn_tui_with_args(&["resume", "--last"], &[], 120, 30);
    let notices = wait_for(&mut newest, "The newest session cannot be read: damaged");
    assert!(
        notices.contains("Ignored settings: edit.mode (cannot be read, exact is used)"),
        "{notices}"
    );
}

#[tokio::test]
async fn an_editor_sees_why_a_session_cannot_be_read() {
    let fixture = fixture_with_unreadable_sessions("unreadable-sessions-acp").await;
    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let listed = client
        .call("session/list", json!({ "cwd": fixture.root }), |_, _| {
            json!({})
        })
        .await;
    let titles = listed["result"]["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|session| (session["sessionId"].as_str().unwrap(), &session["title"]))
        .collect::<Vec<_>>();
    assert_eq!(
        titles,
        [
            ("s-damaged", &json!("cannot be read: damaged")),
            ("s-newer", &json!("cannot be read: made by a newer lh")),
            ("s-good", &json!(null)),
        ]
    );
}
