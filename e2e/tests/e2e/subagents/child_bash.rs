use lh_core::api::config::WriteScope;
use lh_e2e::fixtures::{TestFixture, query_i64s, query_strings};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::json;

#[test]
fn read_only_explore_bash_denials_name_the_specific_reason() {
    let fixture = TestFixture::new("subagent-readonly-denial");
    fixture.suppress_official_extensions();
    let cases = [
        ("deny-redirect", "grep -rl foo . 2>/dev/null", "redirection"),
        ("deny-pipe", "ls | head -n 1", "pipe"),
        ("deny-and", "ls && pwd", "chaining"),
        ("deny-or", "ls || pwd", "chaining"),
        (
            "deny-program",
            "find . -name Cargo.toml",
            "command 'find' is not allowed",
        ),
        ("deny-glob", "ls *.rs", "globs/expansions"),
        (
            "deny-outside",
            "cat ../outside.txt",
            "outside the workspace",
        ),
        (
            "deny-flag",
            "rg --pre sh foo",
            "disallowed flag or argument '--pre' for 'rg'",
        ),
    ];
    let mut replies = vec![MockTurnReply::ToolCall {
        call_id: "spawn-explore".to_owned(),
        name: "subagent".to_owned(),
        args: json!({
            "action": "spawn",
            "agent": "explore",
            "task": "test read-only bash denials",
            "description": "denial checks"
        }),
    }];
    for (call_id, command, _) in cases {
        replies.push(MockTurnReply::ToolCall {
            call_id: call_id.to_owned(),
            name: "bash".to_owned(),
            args: json!({ "command": command }),
        });
    }
    replies.push(MockTurnReply::Text {
        text: "EXPLORE_DONE".to_owned(),
        delay_ms: 0,
    });
    replies.push(MockTurnReply::Text {
        text: "PARENT_DONE".to_owned(),
        delay_ms: 0,
    });
    let server = MockLlmServer::start(replies, "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    fixture.run_exec(&["--json", "--allow-mutations", "check explore denials"]);

    for (call_id, command, expected) in cases {
        let output = tool_output(&server, call_id);
        assert!(
            output.contains(expected),
            "command `{command}` expected `{expected}` in denial output, got: {output}"
        );
    }
}

#[tokio::test]
async fn long_foreground_bash_in_child_stops_instead_of_detaching_and_does_not_wake_finished_child()
{
    let fixture = TestFixture::new("subagent-foreground-stop");
    fixture.suppress_official_extensions();
    let command = if cfg!(windows) {
        "echo early; Start-Sleep -Seconds 60"
    } else {
        "echo early; sleep 60"
    };
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "spawn-general".to_owned(),
                name: "subagent".to_owned(),
                args: json!({
                    "action": "spawn",
                    "agent": "general",
                    "task": "run a long foreground bash command",
                    "description": "long foreground bash"
                }),
            },
            MockTurnReply::ToolCall {
                call_id: "child-long-bash".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": command }),
            },
            MockTurnReply::Text {
                text: "CHILD_DONE_ONCE".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "PARENT_FINISHED".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;
    fixture
        .configure_scoped_async("approval.mode", "yolo", WriteScope::Project)
        .await;
    fixture
        .configure_scoped_async("bash.foreground.stop_seconds", "1", WriteScope::Project)
        .await;

    let mut client = fixture.spawn_acp().await;
    client.initialize_v1().await;
    let session_id = client.new_session(&fixture.root).await;
    let response = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "run long child bash" }]
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(response["result"]["stopReason"], "end_turn", "{response}");

    let bash_output = tool_output(&server, "child-long-bash");
    assert!(bash_output.contains("early"), "bash output: {bash_output}");
    assert!(
        bash_output.contains("timed out after 1s"),
        "expected stop-at-limit timeout, got: {bash_output}"
    );
    assert!(
        !bash_output.contains("moved to background task"),
        "child foreground bash unexpectedly detached: {bash_output}"
    );
    let spawn_output = tool_output(&server, "spawn-general");
    assert!(
        spawn_output.contains("CHILD_DONE_ONCE"),
        "spawn output: {spawn_output}"
    );

    assert_no_detached_child_task(&fixture, &session_id, server.captured_requests().len()).await;
    client.close_session(&session_id).await;
    let _ = client.child.kill().await;
}

async fn assert_no_detached_child_task(
    fixture: &TestFixture,
    session_id: &str,
    request_count: usize,
) {
    let child_ids = query_strings(
        &fixture.sessions_dir().join(format!("{session_id}.db")),
        "SELECT child_id FROM child_run WHERE state = 'completed'",
    )
    .await;
    assert_eq!(
        child_ids.len(),
        1,
        "expected 1 completed child: {child_ids:?}"
    );
    let child_id = &child_ids[0];
    let background_counts = query_i64s(
        &fixture.sessions_dir().join(format!("{child_id}.db")),
        "SELECT COUNT(*) FROM background_task",
    )
    .await;
    assert_eq!(
        background_counts,
        vec![0],
        "expected no detached background_task rows in child db"
    );
    let child_debug = std::fs::read_to_string(fixture.session_dir(child_id).join("debug.jsonl"))
        .unwrap_or_default();
    assert!(
        !child_debug.contains("\"phase\":\"detached\""),
        "expected no detached task lifecycle in child debug log: {child_debug}"
    );
    assert_eq!(
        request_count, 4,
        "expected no spurious extra wakeup turn for child"
    );
}
