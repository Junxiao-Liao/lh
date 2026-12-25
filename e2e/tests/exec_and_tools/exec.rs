use std::fs;

use lh_e2e::fixtures::{TestFixture, execute_statements, query_count};
use lh_e2e::mock_llm::{MockLlmServer, MockTurnReply, tool_output};
use serde_json::{Value, json};

use super::install_auth_provider;

fn expected_location() -> &'static str {
    if cfg!(feature = "bundled") {
        "sandbox"
    } else {
        "host"
    }
}

#[test]
fn exec_rejects_invalid_prompt_combinations_and_missing_credentials_before_turn() {
    let fixture = TestFixture::new("exec-preflight");
    fixture.suppress_official_extensions();

    let empty = fixture.run_exec_raw(&["--json"], Some(""), &[]);
    assert_eq!(empty.status.code(), Some(2));
    assert_eq!(
        serde_json::from_slice::<Value>(&empty.stdout).unwrap()["status"],
        "invalid"
    );

    assert_eq!(
        fixture
            .run_exec_raw(&["--json", "--jsonl", "hi"], None, &[])
            .status
            .code(),
        Some(2)
    );

    let server = MockLlmServer::start(vec![], "ALLOW");
    install_auth_provider(
        &fixture,
        &server.base_url(),
        "[provider.auth]\nkind = \"api-key\"\nenv_var = \"LH_TEST_MISSING_CRED\"\n",
        "chat-completions",
    );
    fixture.configure_model_blocking("mock/m1");
    let no_cred = fixture.run_exec_raw(&["--json", "hello"], None, &[]);
    assert_eq!(no_cred.status.code(), Some(2));
    let parsed: Value = serde_json::from_slice(&no_cred.stdout).unwrap();
    assert_eq!(parsed["status"], "invalid");
    assert!(
        parsed["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("LH_TEST_MISSING_CRED")
    );

    let missing_session = fixture.run_exec_raw(
        &["--json", "--session", "does-not-exist", "hello"],
        None,
        &[("LH_TEST_MISSING_CRED", "secret-key-val-123456")],
    );
    assert_eq!(missing_session.status.code(), Some(2));
    assert!(!fixture.sessions_dir().join("does-not-exist.db").exists());
}

#[test]
fn exec_runs_read_only_task_via_arg_and_stdin_with_text_json_and_jsonl() {
    let fixture = TestFixture::new("exec-read-only");
    fixture.suppress_official_extensions();
    fs::write(fixture.root.join("note.txt"), "alpha line\n").unwrap();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "Merged ok.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::ToolCall {
                call_id: "c1".to_owned(),
                name: "read".to_owned(),
                args: json!({ "path": "note.txt" }),
            },
            MockTurnReply::Text {
                text: "Read alpha line.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "From stdin ok.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "Jsonl complete.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());

    let merged_out = fixture.run_exec_raw(
        &["--quiet", "--model", "mock/m1", "Summarize"],
        Some("piped content"),
        &[],
    );
    assert_eq!(merged_out.status.code(), Some(0));
    assert!(merged_out.stderr.is_empty());
    assert!(
        server
            .recorded_requests()
            .iter()
            .any(|r| r.contains("Summarize")
                && r.contains("<stdin>")
                && r.contains("piped content"))
    );

    fixture.configure_model_blocking("mock/m1");
    let text_out = fixture.run_exec(&["Read note.txt"]);
    let stdout = String::from_utf8_lossy(&text_out.stdout);
    assert_eq!(stdout.trim(), "Read alpha line.");
    assert!(!stdout.contains('\x1b'));

    let json_out = fixture.run_exec_raw(&["--json"], Some("From stdin"), &[]);
    assert_eq!(json_out.status.code(), Some(0));
    let json_val: Value = serde_json::from_slice(&json_out.stdout).unwrap();
    assert_eq!(json_val["status"], "completed");
    assert_eq!(json_val["final_text"], "From stdin ok.");
    assert_eq!(json_val["allow_mutations"], false);
    assert_eq!(json_val["execution_location"], expected_location());
    assert_eq!(json_val["model"], "mock/m1");
    assert!(json_val["usage"]["reported_tokens"].as_u64().unwrap() > 0);

    let jsonl_out = fixture.run_exec(&["--jsonl", "Run stream"]);
    let lines: Vec<Value> = String::from_utf8_lossy(&jsonl_out.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(lines.iter().any(|e| e["type"] == "start"));
    assert!(
        lines
            .iter()
            .any(|e| e["type"] == "turn" && e["phase"] == "started")
    );
    assert!(lines.iter().any(|e| e["type"] == "usage"));
    assert!(
        lines
            .iter()
            .any(|e| e["type"] == "result" && e["status"] == "completed")
    );
}

#[test]
fn exec_gates_mutations_allows_with_flag_and_still_respects_reviewer_escalation() {
    let fixture = TestFixture::new("exec-mutations");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "w1".to_owned(),
                name: "write".to_owned(),
                args: json!({ "path": "created.txt", "content": "hi\n" }),
            },
            MockTurnReply::Text {
                text: "Could not write.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::ToolCall {
                call_id: "w2".to_owned(),
                name: "write".to_owned(),
                args: json!({ "path": "created.txt", "content": "hi\n" }),
            },
            MockTurnReply::Text {
                text: "Wrote created.txt.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");

    let denied = fixture.run_exec_raw(&["--json", "Create file"], None, &[]);
    assert_eq!(denied.status.code(), Some(3));
    let denied_json: Value = serde_json::from_slice(&denied.stdout).unwrap();
    assert_eq!(denied_json["status"], "approval_required");
    assert!(!fixture.root.join("created.txt").exists());

    let allowed = fixture.run_exec(&["--json", "--allow-mutations", "Create file"]);
    let allowed_json: Value = serde_json::from_slice(&allowed.stdout).unwrap();
    assert_eq!(allowed_json["status"], "completed");
    assert_eq!(allowed_json["allow_mutations"], true);
    assert_eq!(
        fs::read_to_string(fixture.root.join("created.txt")).unwrap(),
        "hi\n"
    );

    let rt = tokio::runtime::Runtime::new().unwrap();
    assert_eq!(
        rt.block_on(query_count(
            &fixture.project_config_db(),
            "SELECT COUNT(*) FROM project_grant"
        )),
        0
    );

    let escalate_server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "w3".to_owned(),
                name: "write".to_owned(),
                args: json!({ "path": "escalated.txt", "content": "no\n" }),
            },
            MockTurnReply::Text {
                text: "Escalated.".to_owned(),
                delay_ms: 0,
            },
        ],
        "REVIEW\nrisky write",
    );
    fixture.install_mock_provider(&escalate_server.base_url());
    let escalated = fixture.run_exec_raw(&["--json", "--allow-mutations", "Escalate"], None, &[]);
    assert_eq!(escalated.status.code(), Some(3));
    assert!(!fixture.root.join("escalated.txt").exists());
}

#[test]
fn exec_omits_ask_resumes_parent_and_rejects_child() {
    let fixture = TestFixture::new("exec-ask-resume");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "a1".to_owned(),
                name: "ask".to_owned(),
                args: json!({ "questions": [{ "question": "Select environment", "options": [{ "label": "staging" }, { "label": "prod" }], "allow_freeform": false }] }),
            },
            MockTurnReply::Text {
                text: "Need input first.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "Resumed with staging.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");

    let asked = fixture.run_exec(&["--json", "Deploy app"]);
    let asked_json: Value = serde_json::from_slice(&asked.stdout).unwrap();
    let session_id = asked_json["session_id"].as_str().unwrap();
    let bodies = server.recorded_json_requests();
    assert!(
        bodies[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["function"]["name"] != "ask")
    );
    assert!(lh_e2e::mock_llm::tool_output(&server, "a1").contains("unknown tool ask"));

    let resumed = fixture.run_exec(&["--json", "--session", session_id, "staging"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&resumed.stdout).unwrap()["final_text"],
        "Resumed with staging."
    );

    let child_id = "child-only-1";
    let dir = fixture.sessions_dir();
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        drop(
            lh_core::bootstrap::open_session(
                &dir,
                &lh_core::api::storage::SessionId::new(child_id).unwrap(),
                lh_core::api::storage::TimestampMs(1),
            )
            .await
            .unwrap(),
        );
        execute_statements(
            &dir.join(format!("{child_id}.db")),
            &[&format!(
                "UPDATE session_metadata SET parent_session_id = '{session_id}'"
            )],
        )
        .await;
    });
    assert_eq!(
        fixture
            .run_exec_raw(&["--json", "--session", child_id, "hi"], None, &[])
            .status
            .code(),
        Some(2)
    );
}

#[cfg(unix)]
#[test]
fn exec_interrupt_and_secret_redaction_work_cleanly() {
    use std::process::Stdio;
    use std::time::Duration;

    let fixture = TestFixture::new("exec-interrupt-secret");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "slow done".to_owned(),
            delay_ms: 4000,
        }],
        "ALLOW",
    );
    install_auth_provider(
        &fixture,
        &server.base_url(),
        "[provider.auth]\nkind = \"api-key\"\nenv_var = \"LH_TEST_SECRET_ENV\"\n",
        "chat-completions",
    );
    fixture.configure_model_blocking("mock/m1");

    let child = fixture
        .command(&["exec", "--json", "Wait and interrupt"])
        .env("LH_TEST_SECRET_ENV", "sk-secret-never-leak-98765")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    server.wait_for_request(Duration::from_secs(10));
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(child.id() as i32),
        nix::sys::signal::Signal::SIGINT,
    )
    .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(4));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stdout.contains("sk-secret-never-leak-98765"));
    assert!(!stderr.contains("sk-secret-never-leak-98765"));
    assert_eq!(
        serde_json::from_str::<Value>(&stdout).unwrap()["status"],
        "interrupted"
    );
}

#[test]
fn exec_loads_explicit_ext_flag_tool() {
    let fixture = TestFixture::new("exec-explicit-ext");
    fixture.suppress_official_extensions();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "ext-call-1".to_owned(),
                name: "explicit_ping".to_owned(),
                args: json!({ "word": "flag-works" }),
            },
            MockTurnReply::Text {
                text: "Explicit extension tool ran.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let ext_dir = fixture.write_extension(
        "adhoc-ext",
        "name = \"adhoc\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
        r#"register_tool("explicit_ping", "Echoes word", { type = "object", properties = { word = { type = "string" } }, required = { "word" } }, function(args) return "explicit-pong:" .. tostring(args.word or "") end)"#,
    );
    let output = fixture.run_exec(&[
        "--json",
        "--ext",
        ext_dir.to_str().unwrap(),
        "Call explicit_ping",
    ]);
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["final_text"],
        "Explicit extension tool ran."
    );
    assert!(
        server
            .recorded_requests()
            .join("\n")
            .contains("explicit-pong:flag-works")
    );
}

#[test]
fn exec_events_carry_the_exit_code_of_a_command() {
    let server = MockLlmServer::start_texts(vec![
        MockTurnReply::ToolCall {
            call_id: "fails".to_owned(),
            name: "bash".to_owned(),
            args: json!({ "command": "exit 3" }),
        },
        MockTurnReply::Text {
            text: "saw it".to_owned(),
            delay_ms: 0,
        },
    ]);
    let fixture = TestFixture::new("exec-exit-code");
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let run = fixture.run_exec(&["--jsonl", "--allow-mutations", "run it"]);
    let finished: Value = String::from_utf8_lossy(&run.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .find(|event: &Value| event["type"] == "tool" && event["phase"] == "completed")
        .unwrap();
    assert_eq!(finished["exit_code"], 3, "{finished}");
}

#[test]
fn the_last_output_of_a_command_that_was_quiet_before_is_kept() {
    let count = 12;
    let command = |number: usize| json!({ "command": format!("sleep 0.3; echo LAST_{number}") });
    let mut replies = (0..count)
        .map(|number| MockTurnReply::ToolCall {
            call_id: format!("quiet-{number}"),
            name: "bash".to_owned(),
            args: command(number),
        })
        .collect::<Vec<_>>();
    replies.push(MockTurnReply::Text {
        text: "all seen".to_owned(),
        delay_ms: 0,
    });
    let server = MockLlmServer::start_texts(replies);
    let fixture = TestFixture::new("exec-last-output");
    fixture.suppress_official_extensions();
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model_blocking("mock/m1");
    let run = fixture.run_exec(&["--allow-mutations", "run them"]);
    assert!(run.status.success());
    for number in 0..count {
        let output = tool_output(&server, &format!("quiet-{number}"));
        assert!(output.contains(&format!("LAST_{number}")), "{output}");
    }
}
