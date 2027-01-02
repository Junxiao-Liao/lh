use std::{
    path::Path,
    time::{Duration, Instant},
};

use lh_e2e::{
    acp_client::AcpClient,
    fixtures::{TestFixture, user_texts},
    mock_llm::{MockLlmServer, MockTurnReply},
};
use rusqlite::{Connection, OpenFlags};
use serde_json::json;

const ERROR_MESSAGES: &str = "SELECT message FROM errors ORDER BY id";
const ENTRY_COUNT: &str = "SELECT CAST(COUNT(*) AS TEXT) FROM message_entry";

#[derive(Clone, Copy, Debug)]
enum Access {
    Ordinary,
    ReadOnly,
}

#[tokio::test]
async fn outside_programs_read_the_databases_of_a_running_lh() {
    let refusals = ["first_refusal", "second_refusal", "third_refusal"];
    let server = MockLlmServer::start_texts(
        refusals
            .into_iter()
            .flat_map(|refusal| [answer(), refuse(refusal)])
            .chain([answer()])
            .collect(),
    );
    let fixture = TestFixture::new("outside-readers");
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    let mut lh = fixture.spawn_acp().await;
    lh.initialize_v1().await;
    let session_id = lh.new_session(&fixture.root).await;
    let session = fixture.session_db(&session_id);
    let log = fixture.roots().log_database();

    prompt(&mut lh, &session_id, "before").await;
    prompt(&mut lh, &session_id, "before, refused").await;
    wait_for_error(&log, refusals[0]).await;

    for (access, refusal) in [(Access::Ordinary, 1), (Access::ReadOnly, 2)] {
        let session_reader = open(&session, access);
        let log_reader = open(&log, access);
        for reader in [&session_reader, &log_reader] {
            reader.execute_batch("BEGIN").unwrap();
        }
        let entries = rows(&session_reader, ENTRY_COUNT);
        assert_eq!(rows(&log_reader, ERROR_MESSAGES).len(), refusal);

        prompt(&mut lh, &session_id, &format!("during {access:?}")).await;
        prompt(&mut lh, &session_id, &format!("during {access:?}, refused")).await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert_eq!(rows(&session_reader, ENTRY_COUNT), entries, "{access:?}");
        for reader in [&session_reader, &log_reader] {
            reader.execute_batch("COMMIT").unwrap();
        }
        assert_ne!(rows(&session_reader, ENTRY_COUNT), entries, "{access:?}");
        for reader in [session_reader, log_reader] {
            reader
                .close()
                .unwrap_or_else(|(_, error)| panic!("{access:?}: {error}"));
        }
        wait_for_error(&log, refusals[refusal]).await;
    }

    prompt(&mut lh, &session_id, "after").await;
    lh.close_stdin();
    let status = tokio::time::timeout(Duration::from_secs(10), lh.child.wait())
        .await
        .expect("lh acp did not exit within 10 s after its input was closed")
        .unwrap();
    assert!(status.success(), "lh acp ended with {status}");

    for database in [&session, &log] {
        for access in [Access::ReadOnly, Access::Ordinary] {
            assert_eq!(
                rows(&open(database, access), "PRAGMA integrity_check"),
                ["ok"],
                "{} {access:?}",
                database.display()
            );
        }
    }
    assert_eq!(
        rows(&open(&log, Access::ReadOnly), ERROR_MESSAGES).len(),
        refusals.len()
    );
    assert_eq!(
        user_texts(&fixture.try_snapshot_session(&session_id).unwrap().all),
        [
            "before",
            "before, refused",
            "during Ordinary",
            "during Ordinary, refused",
            "during ReadOnly",
            "during ReadOnly, refused",
            "after"
        ]
    );
}

fn answer() -> MockTurnReply {
    MockTurnReply::Text {
        text: "done".to_owned(),
        delay_ms: 0,
    }
}

fn refuse(code: &str) -> MockTurnReply {
    MockTurnReply::Status {
        status: 400,
        content_type: "application/json",
        body: json!({ "error": { "message": "refused", "code": code } }).to_string(),
    }
}

async fn prompt(lh: &mut AcpClient, session_id: &str, text: &str) {
    lh.call(
        "session/prompt",
        json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": text }] }),
        |_, _| json!({}),
    )
    .await;
}

fn open(database: &Path, access: Access) -> Connection {
    match access {
        Access::Ordinary => Connection::open(database),
        Access::ReadOnly => Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY),
    }
    .unwrap_or_else(|error| panic!("{access:?} {}: {error}", database.display()))
}

fn rows(database: &Connection, query: &str) -> Vec<String> {
    database
        .prepare(query)
        .and_then(|mut statement| statement.query_map((), |row| row.get(0))?.collect())
        .unwrap_or_else(|error| panic!("{query}: {error}"))
}

async fn wait_for_error(log: &Path, message: &str) {
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        let messages = if log.is_file() {
            Connection::open_with_flags(log, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .and_then(|database| {
                    database
                        .prepare(ERROR_MESSAGES)?
                        .query_map((), |row| row.get(0))?
                        .collect::<rusqlite::Result<Vec<String>>>()
                })
                .map_err(|error| error.to_string())
        } else {
            Err("there is no log yet".to_owned())
        };
        if messages
            .as_ref()
            .is_ok_and(|messages| messages.iter().any(|stored| stored.contains(message)))
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{message:?} is missing in {}: {messages:?}",
            log.display()
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}
