use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use lh_e2e::{
    fixtures::{TestFixture, execute_statements, query_strings},
    mock_llm::{MockLlmServer, MockTurnReply, request_system_text, request_tool_names},
};
use serde_json::{Value, json};

const SESSION_WITH_MEMORY_CALLS: [&str; 3] = [
    r#"INSERT INTO message_entry (ordinal, parent_ordinal, kind, payload, created_at_ms)
       SELECT leaf + place, leaf + place - 1, kind, payload, 5
       FROM (SELECT max(ordinal) AS leaf FROM message_entry),
       (SELECT 1 AS place, 'user_message' AS kind, '"keep this"' AS payload
        UNION ALL SELECT 2, 'tool_call', '{"call_id":"m1","tool_name":"memory","arguments":"{\"action\":\"remember\",\"body\":\"b\",\"hook\":\"h\",\"source\":\"user\",\"title\":\"OLD_ENTRY\",\"type\":\"decision\"}"}'
        UNION ALL SELECT 3, 'tool_result', '{"call_id":"m1","tool_name":"memory","operation":"entries/old-entry.md","execution_outcome":"completed","effect_outcome":"committed","bounded_output":"Memory saved: OLD_ENTRY","duration_ms":7}'
        UNION ALL SELECT 4, 'assistant_message', '"KEPT_IT"'
        UNION ALL SELECT 5, 'turn_boundary', '{}')"#,
    "INSERT INTO approval_decision (call_entry, action_kind, resource, verdict, reason, outcome, grant_scope, created_at_ms)
     SELECT ordinal, 'memory-write', '/projects/old/memory/entries', 'unavailable', NULL, 'allowed', 'once', 5
     FROM message_entry WHERE kind = 'tool_call'",
    "UPDATE transcript_branch SET active_leaf = (SELECT max(ordinal) FROM message_entry)",
];

fn text(text: &str) -> MockTurnReply {
    MockTurnReply::Text {
        text: text.to_owned(),
        delay_ms: 0,
    }
}

fn start_mock(fixture: &TestFixture, turns: Vec<MockTurnReply>) -> MockLlmServer {
    let server = MockLlmServer::start(turns, "ALLOW");
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    server
}

fn write_entry(memory: &Path) -> PathBuf {
    let entry = memory.join("entries").join("old-entry.md");
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::write(&entry, "SAVED_ENTRY").unwrap();
    entry
}

fn exec_session_id(output: &std::process::Output) -> String {
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["session_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn a_session_with_memory_calls_opens_shows_them_and_continues() {
    let fixture = TestFixture::new("old-memory-calls");
    let server = start_mock(
        &fixture,
        vec![
            text("first answer"),
            MockTurnReply::ToolCall {
                call_id: "w1".to_owned(),
                name: "write".to_owned(),
                args: json!({ "path": "new.txt", "content": "new\n" }),
            },
            text("went on"),
        ],
    );
    let id = exec_session_id(&fixture.run_exec(&["--json", "start"]));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(execute_statements(
        &fixture.session_db(&id),
        &SESSION_WITH_MEMORY_CALLS,
    ));

    fixture.run_exec(&["--json", "--allow-mutations", "--session", &id, "go on"]);
    let request = server.captured_json_requests().pop().unwrap();
    let conversation = request["messages"].to_string();
    assert!(
        conversation.contains("Memory saved: OLD_ENTRY") && conversation.contains("KEPT_IT"),
        "the old turn is missing: {conversation}"
    );
    assert!(!request_tool_names(&request).contains(&"memory".to_owned()));
    let decisions = runtime.block_on(query_strings(
        &fixture.session_db(&id),
        "SELECT action_kind FROM approval_decision ORDER BY decision_seq",
    ));
    assert_eq!(decisions, ["memory-write", "path-write"]);

    let mut pty = fixture.spawn_tui_with_args(&["resume", &id], &[], 100, 40);
    pty.wait_for_condition(
        |pty| {
            let screen = pty.screen_text();
            ["memory", "OLD_ENTRY", "KEPT_IT", "went on"]
                .iter()
                .all(|shown| screen.contains(shown))
        },
        "the old memory call and the turn after it",
        Duration::from_secs(20),
    )
    .unwrap();
    pty.kill();
}

#[test]
fn the_first_start_deletes_the_saved_memory_of_every_project_and_nothing_else() {
    let fixture = TestFixture::new("delete-memory");
    let server = start_mock(
        &fixture,
        vec![text("first answer"), text("still configured")],
    );
    let id = exec_session_id(&fixture.run_exec(&["--json", "start"]));

    let projects = fixture.roots().projects_dir();
    let own = fixture.project_paths().saved_memory_directory();
    let other = projects.join("other-0123456789abcdef").join("memory");
    let deleted = [&own, &other];
    let entries = deleted.map(|memory| write_entry(memory));
    let kept = [
        fixture.root.join(".agents").join("memory"),
        projects.join("notes").join("memory"),
        projects.join("other-0123456789abcdef").join("memory-notes"),
        fixture.roots().global_dir().join("memory"),
    ]
    .map(|memory| write_entry(&memory));

    for args in [&["--version"][..], &["--help"], &["storage", "--help"]] {
        assert!(fixture.run_lh(args).status.success());
        assert!(entries.iter().all(|entry| entry.is_file()), "{args:?}");
    }

    let output = fixture.run_exec(&["--json", "--session", &id, "go on"]);
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["final_text"], "still configured");
    for memory in deleted {
        assert!(!memory.exists(), "{} is still there", memory.display());
    }
    for entry in kept {
        assert!(entry.is_file(), "{} was deleted", entry.display());
    }
    let request = server.captured_json_requests().pop().unwrap();
    assert!(
        request["messages"].to_string().contains("first answer"),
        "the session lost its first turn: {request}"
    );
    assert!(!request_system_text(&request).contains("SAVED_ENTRY"));
}

#[cfg(unix)]
#[test]
fn deleting_saved_memory_follows_no_symbolic_link() {
    use std::os::unix::fs::symlink;

    let fixture = TestFixture::new("delete-memory-links");
    let projects = fixture.roots().projects_dir();
    let outside = fixture.base.join("outside");
    let linked_project_entry = write_entry(&outside.join("project").join("memory"));
    let linked_memory_entry = write_entry(&outside.join("memory"));
    let linked_file = outside.join("file.md");
    fs::write(&linked_file, "OUTSIDE").unwrap();

    fs::create_dir_all(projects.join("one-0123456789abcdef")).unwrap();
    symlink(
        outside.join("project"),
        projects.join("two-0123456789abcdef"),
    )
    .unwrap();
    symlink(
        outside.join("memory"),
        projects.join("one-0123456789abcdef").join("memory"),
    )
    .unwrap();
    let real = projects.join("three-0123456789abcdef").join("memory");
    write_entry(&real);
    symlink(&linked_file, real.join("link.md")).unwrap();
    symlink(outside.join("memory"), real.join("linked")).unwrap();

    assert!(fixture.run_lh(&["list"]).status.success());
    assert!(!real.exists());
    for entry in [linked_project_entry, linked_memory_entry, linked_file] {
        assert!(entry.is_file(), "{} was deleted", entry.display());
    }
}

#[cfg(unix)]
#[test]
fn a_memory_folder_that_cannot_be_deleted_is_named_and_tried_again() {
    use std::os::unix::fs::PermissionsExt as _;

    let fixture = TestFixture::new("delete-memory-retry");
    let _server = start_mock(&fixture, vec![text("started anyway"), text("again")]);
    let memory = fixture.project_paths().saved_memory_directory();
    let entry = write_entry(&memory);
    let entries = entry.parent().unwrap();
    fs::set_permissions(entries, fs::Permissions::from_mode(0o555)).unwrap();
    let started = fixture.run_exec(&["--json", "start"]);
    fs::set_permissions(entries, fs::Permissions::from_mode(0o755)).unwrap();
    let result: Value = serde_json::from_slice(&started.stdout).unwrap();
    assert_eq!(result["final_text"], "started anyway");
    let told = String::from_utf8_lossy(&started.stderr).into_owned();
    assert!(
        told.contains("could not delete the memory") && told.contains(memory.to_str().unwrap()),
        "stderr={told}"
    );
    assert!(entry.is_file());

    let started = fixture.run_exec(&["--json", "start again"]);
    let told = String::from_utf8_lossy(&started.stderr).into_owned();
    assert!(!told.contains("could not delete"), "stderr={told}");
    assert!(!memory.exists());
}
