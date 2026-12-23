use std::{collections::BTreeSet, process::Stdio, time::Duration};

use lh_core::api::session::EntryKind;
use lh_e2e::fixtures::{
    TestFixture, query_strings, wait_for_new_session_id, wait_for_session_snapshot,
};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::process::ChildGuard;
use serde_json::Value;

#[test]
fn sigkill_mid_stream_checkpoints_partial_assistant_entry() {
    let fixture = TestFixture::new("partial-stream-kill");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::GatedPartialText {
                prefix: "CHECKPOINTED_STREAM_PREFIX_99".to_owned(),
            },
            MockTurnReply::Text {
                text: "resumed cleanly".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");

    let mut command = fixture.command(&["exec", "--json", "stream then crash"]);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = ChildGuard::spawn(command).unwrap();
    server.wait_for_request(Duration::from_secs(8));
    let session_id = wait_for_new_session_id(&fixture, &BTreeSet::new());
    wait_for_session_snapshot(
        &fixture,
        &session_id,
        |snapshot| {
            snapshot.all.iter().any(|entry| {
                entry.kind == EntryKind::PartialAssistant
                    || entry.payload.contains("CHECKPOINTED_STREAM_PREFIX_99")
            })
        },
        "partial assistant checkpoint written before SIGKILL",
    );
    child.kill().unwrap();
    let _ = child.wait().unwrap();
    server.release_holds();

    let session_db = fixture.sessions_dir().join(format!("{session_id}.db"));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let partials = rt.block_on(query_strings(
        &session_db,
        "SELECT payload FROM message_entry WHERE kind = 'partial_assistant' OR payload LIKE '%CHECKPOINTED_STREAM_PREFIX_99%'",
    ));
    assert!(
        !partials.is_empty(),
        "expected persisted partial assistant entry after SIGKILL"
    );

    let resumed = fixture.run_exec(&["--json", "--session", &session_id, "continue after crash"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&resumed.stdout).unwrap()["final_text"],
        "resumed cleanly"
    );
}
