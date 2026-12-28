use lh_e2e::failure_details::ShownCommand;
use std::{collections::BTreeSet, process::Stdio, time::Duration};

use lh_core::api::session::EntryKind;
use lh_e2e::fixtures::{
    TestFixture, execute_statements, query_strings, wait_for_new_session_id,
    wait_for_session_snapshot,
};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply};
use lh_e2e::process::ChildGuard;
use serde_json::{Value, json};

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
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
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

fn reasoning_reply(thinking: &str, answer: &str) -> MockTurnReply {
    let thought = json!({ "choices": [{ "delta": { "reasoning_details": [{ "type": "reasoning.text", "index": 0, "id": "thought", "text": thinking }] }, "finish_reason": Value::Null }] });
    let text = json!({ "choices": [{ "delta": { "content": answer }, "finish_reason": "stop" }], "usage": { "prompt_tokens": 20, "completion_tokens": 9 } });
    MockTurnReply::Raw {
        content_type: "text/event-stream",
        payload: format!("data: {thought}\n\ndata: {text}\n\ndata: [DONE]\n\n"),
    }
}

#[test]
fn checkpointed_draft_survives_when_the_final_answer_cannot_be_stored() {
    let fixture = TestFixture::new("partial-stream-store-failure");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::Text {
            text: "same answer".to_owned(),
            delay_ms: 0,
        },
        reasoning_reply(&"CHECKPOINTED_THOUGHT ".repeat(400), "same answer"),
    ]);
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&["--json", "first question"]);
    let session_id = fixture.only_session_id();
    let session_db = fixture.sessions_dir().join(format!("{session_id}.db"));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(execute_statements(
        &session_db,
        &["CREATE UNIQUE INDEX refuse_repeated_payload ON message_entry (payload)"],
    ));

    let failed = fixture
        .command(&[
            "exec",
            "--json",
            "--session",
            &session_id,
            "second question",
        ])
        .stdin(Stdio::null())
        .shown_output()
        .unwrap();
    assert!(!failed.status.success(), "{failed:?}");
    let kinds = runtime.block_on(query_strings(
        &session_db,
        "SELECT kind FROM message_entry WHERE payload LIKE '%CHECKPOINTED_THOUGHT%' ORDER BY ordinal",
    ));
    assert_eq!(kinds, ["partial_assistant"]);
}
