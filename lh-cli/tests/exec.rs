#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::VecDeque,
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
enum MockTurnReply {
    Text {
        text: String,
        delay_ms: u64,
    },
    ToolCall {
        call_id: String,
        name: String,
        args: Value,
    },
    Raw {
        content_type: &'static str,
        payload: String,
    },
}

struct MockLlmServer {
    port: u16,
    shutdown: Arc<AtomicBool>,
    #[cfg_attr(not(unix), allow(dead_code))]
    request_seen: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<String>>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockLlmServer {
    fn start(turns: Vec<MockTurnReply>, review_reply: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock llm");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let shutdown = Arc::new(AtomicBool::new(false));
        let request_seen = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let queue = Arc::new(Mutex::new(VecDeque::from(turns)));
        let review_text = Arc::new(review_reply.to_owned());
        let flag = Arc::clone(&shutdown);
        let seen = Arc::clone(&request_seen);
        let req_log = Arc::clone(&requests);
        let handle = thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        let queue = Arc::clone(&queue);
                        let review_text = Arc::clone(&review_text);
                        let seen = Arc::clone(&seen);
                        let req_log = Arc::clone(&req_log);
                        thread::spawn(move || {
                            serve_http(stream, &queue, &review_text, &seen, &req_log)
                        });
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            shutdown,
            request_seen,
            requests,
            handle: Some(handle),
        }
    }

    fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn recorded_requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    #[cfg_attr(not(unix), allow(dead_code))]
    fn wait_for_request(&self, timeout: Duration) {
        let deadline = std::time::Instant::now() + timeout;
        while !self.request_seen.load(Ordering::SeqCst) {
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for mock LLM request"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for MockLlmServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve_http(
    mut stream: std::net::TcpStream,
    queue: &Mutex<VecDeque<MockTurnReply>>,
    review_text: &str,
    request_seen: &AtomicBool,
    requests: &Mutex<Vec<String>>,
) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut content_length = 0usize;
    let mut header_end = None;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if header_end.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    header_end = Some(pos + 4);
                    let headers = String::from_utf8_lossy(&buf[..pos]);
                    for line in headers.lines() {
                        if let Some((name, val)) = line.split_once(':')
                            && name.eq_ignore_ascii_case("content-length")
                        {
                            content_length = val.trim().parse().unwrap_or(0);
                        }
                    }
                }
                if let Some(end) = header_end
                    && buf.len() >= end + content_length
                {
                    break;
                }
            }
            Err(_) => return,
        }
    }
    let body_bytes = header_end
        .map(|end| &buf[end..buf.len().min(end + content_length)])
        .unwrap_or(&[]);
    let body: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
    let body_str = body.to_string();
    requests.lock().unwrap().push(body_str.clone());
    let is_reviewer = body_str.contains("command approval reviewer");
    if is_reviewer {
        let payload = serde_json::json!({
            "choices": [{
                "message": { "content": review_text },
                "finish_reason": "stop"
            }]
        })
        .to_string();
        write_http(&mut stream, "application/json", &payload);
        return;
    }

    let reply = queue
        .lock()
        .unwrap()
        .pop_front()
        .unwrap_or(MockTurnReply::Text {
            text: "fallback done".to_owned(),
            delay_ms: 0,
        });
    match reply {
        MockTurnReply::Text { text, delay_ms } => {
            request_seen.store(true, Ordering::SeqCst);
            if delay_ms > 0 {
                thread::sleep(Duration::from_millis(delay_ms));
            }
            let event1 = serde_json::json!({
                "choices": [{ "delta": { "content": text }, "finish_reason": Value::Null }]
            });
            let event2 = serde_json::json!({
                "choices": [{ "delta": {}, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 12, "completion_tokens": 5 }
            });
            let sse = format!("data: {event1}\n\ndata: {event2}\n\ndata: [DONE]\n\n");
            write_http(&mut stream, "text/event-stream", &sse);
        }
        MockTurnReply::Raw {
            content_type,
            payload,
        } => {
            write_http(&mut stream, content_type, &payload);
        }
        MockTurnReply::ToolCall {
            call_id,
            name,
            args,
        } => {
            let event1 = serde_json::json!({
                "choices": [{
                    "delta": {
                        "tool_calls": [{
                            "index": 0,
                            "id": call_id,
                            "function": {
                                "name": name,
                                "arguments": args.to_string(),
                            }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }],
                "usage": { "prompt_tokens": 14, "completion_tokens": 7 }
            });
            let sse = format!("data: {event1}\n\ndata: [DONE]\n\n");
            write_http(&mut stream, "text/event-stream", &sse);
        }
    }
}

fn write_http(stream: &mut std::net::TcpStream, content_type: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

struct ExecFixture {
    base: PathBuf,
    root: PathBuf,
    home: PathBuf,
}

impl ExecFixture {
    fn new(tag: &str) -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "lh-exec-{tag}-{}-{time}-{serial}",
            std::process::id()
        ));
        let root = base.join("project");
        let home = base.join("home");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::write(root.join("AGENTS.md"), "# test project\n").unwrap();
        Self { base, root, home }
    }

    fn install_mock_provider(&self, base_url: &str, auth_toml: &str) {
        self.install_mock_provider_for(base_url, auth_toml, "chat-completions");
    }

    fn install_mock_provider_for(&self, base_url: &str, auth_toml: &str, wire_format: &str) {
        let ext_src = self.base.join("mock-provider-ext");
        fs::create_dir_all(&ext_src).unwrap();
        fs::write(
            ext_src.join("extension.toml"),
            format!(
                "name = \"mockprov\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n\n[provider]\nid = \"mock\"\nbase_url = \"{base_url}\"\nformat = \"{wire_format}\"\n{auth_toml}\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n"
            ),
        )
        .unwrap();
        fs::write(ext_src.join("main.lua"), "").unwrap();
        let _ = Command::new(env!("CARGO_BIN_EXE_lh"))
            .args(["remove", "mockprov"])
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .output();
        let install_out = Command::new(env!("CARGO_BIN_EXE_lh"))
            .args(["install", ext_src.to_str().unwrap()])
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .output()
            .unwrap();
        assert!(
            install_out.status.success(),
            "install mock extension failed: {}",
            String::from_utf8_lossy(&install_out.stderr)
        );
    }

    fn configure_model(&self, model: &str) {
        self.configure_key("model", model);
    }

    fn configure_key(&self, key: &str, value: &str) {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            lh_core::ensure_state_tree(&self.root).unwrap();
            let project = lh_core::bootstrap::open_project_database(&self.root);
            let user = lh_core::bootstrap::open_user_database(&self.home);
            let mut writer =
                lh_core::bootstrap::open_configuration_writer(project, user, Vec::new())
                    .await
                    .unwrap();
            writer
                .set(
                    key,
                    value,
                    lh_core::WriteScope::Project,
                    lh_core::TimestampMs(1),
                )
                .await
                .unwrap();
        });
    }

    fn run_exec(
        &self,
        args: &[&str],
        stdin_data: Option<&str>,
        envs: &[(&str, &str)],
    ) -> std::process::Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_lh"));
        cmd.arg("exec")
            .args(args)
            .current_dir(&self.root)
            .env("HOME", &self.home);
        for (k, v) in envs {
            cmd.env(k, v);
        }
        if stdin_data.is_some() {
            cmd.stdin(Stdio::piped());
        } else {
            cmd.stdin(Stdio::null());
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        if let Some(data) = stdin_data
            && let Some(mut stdin) = child.stdin.take()
        {
            stdin.write_all(data.as_bytes()).unwrap();
        }
        child.wait_with_output().unwrap()
    }
}

impl Drop for ExecFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn has_ansi(text: &str) -> bool {
    text.contains('\x1b')
}

fn expected_location() -> &'static str {
    if cfg!(feature = "bundled") {
        "sandbox"
    } else {
        "host"
    }
}

#[test]
fn exec_rejects_invalid_prompt_combinations_and_missing_credentials_before_turn() {
    let fixture = ExecFixture::new("preflight");

    let empty = fixture.run_exec(&["--json"], Some(""), &[]);
    assert_eq!(empty.status.code(), Some(2));
    let parsed: Value = serde_json::from_slice(&empty.stdout).unwrap();
    assert_eq!(parsed["status"], "invalid");

    let conflict = fixture.run_exec(&["--json", "--jsonl", "hi"], None, &[]);
    assert_eq!(conflict.status.code(), Some(2));

    let server = MockLlmServer::start(vec![], "ALLOW");
    fixture.install_mock_provider(
        &server.base_url(),
        "[provider.auth]\nkind = \"api-key\"\nenv_var = \"LH_TEST_MISSING_CRED\"\n",
    );
    fixture.configure_model("mock/m1");
    let no_cred = fixture.run_exec(&["--json", "hello"], None, &[]);
    assert_eq!(no_cred.status.code(), Some(2));
    let parsed: Value = serde_json::from_slice(&no_cred.stdout).unwrap();
    assert_eq!(parsed["status"], "invalid");
    assert!(
        parsed["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("LH_TEST_MISSING_CRED"),
        "missing credential error should include env var hint: {parsed}"
    );

    let missing_session = fixture.run_exec(
        &["--json", "--session", "does-not-exist", "hello"],
        None,
        &[("LH_TEST_MISSING_CRED", "secret-key-val-123456")],
    );
    assert_eq!(missing_session.status.code(), Some(2));
    assert!(!lh_core::bootstrap::session_exists(
        &fixture.root,
        &lh_core::SessionId::new("does-not-exist").unwrap()
    ));
}

#[test]
fn exec_runs_read_only_task_via_arg_and_stdin_with_text_json_and_jsonl() {
    let fixture = ExecFixture::new("read-only");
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
                args: serde_json::json!({ "path": "note.txt" }),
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
    fixture.install_mock_provider(&server.base_url(), "[provider.auth]\nkind = \"none\"\n");

    let merged_out = fixture.run_exec(
        &["--quiet", "--model", "mock/m1", "Summarize"],
        Some("piped content"),
        &[],
    );
    assert_eq!(merged_out.status.code(), Some(0));
    assert!(merged_out.stderr.is_empty());
    let reqs = server.recorded_requests();
    assert!(
        reqs.iter().any(|r| r.contains("Summarize")
            && r.contains("<stdin>")
            && r.contains("piped content")),
        "expected positional prompt and stdin to merge: {reqs:?}"
    );

    fixture.configure_model("mock/m1");

    let text_out = fixture.run_exec(&["Read note.txt"], None, &[]);
    assert_eq!(text_out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&text_out.stdout);
    assert_eq!(stdout.trim(), "Read alpha line.");
    assert!(!has_ansi(&stdout));

    let json_out = fixture.run_exec(&["--json"], Some("From stdin"), &[]);
    assert_eq!(json_out.status.code(), Some(0));
    let json_val: Value = serde_json::from_slice(&json_out.stdout).unwrap();
    assert_eq!(json_val["status"], "completed");
    assert_eq!(json_val["final_text"], "From stdin ok.");
    assert_eq!(json_val["allow_mutations"], false);
    assert_eq!(json_val["execution_location"], expected_location());
    assert_eq!(json_val["model"], "mock/m1");
    assert!(json_val["usage"]["reported_tokens"].as_u64().unwrap() > 0);

    let jsonl_out = fixture.run_exec(&["--jsonl", "Run stream"], None, &[]);
    assert_eq!(jsonl_out.status.code(), Some(0));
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
    let fixture = ExecFixture::new("mutations");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "w1".to_owned(),
                name: "write".to_owned(),
                args: serde_json::json!({ "path": "created.txt", "content": "hi\n" }),
            },
            MockTurnReply::Text {
                text: "Could not write.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::ToolCall {
                call_id: "w2".to_owned(),
                name: "write".to_owned(),
                args: serde_json::json!({ "path": "created.txt", "content": "hi\n" }),
            },
            MockTurnReply::Text {
                text: "Wrote created.txt.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url(), "[provider.auth]\nkind = \"none\"\n");
    fixture.configure_model("mock/m1");

    let denied = fixture.run_exec(&["--json", "Create file"], None, &[]);
    assert_eq!(denied.status.code(), Some(3));
    let denied_json: Value = serde_json::from_slice(&denied.stdout).unwrap();
    assert_eq!(denied_json["status"], "approval_required");
    assert_eq!(denied_json["error"]["kind"], "approval_required");
    assert!(!fixture.root.join("created.txt").exists());

    let allowed = fixture.run_exec(&["--json", "--allow-mutations", "Create file"], None, &[]);
    assert_eq!(allowed.status.code(), Some(0));
    let allowed_json: Value = serde_json::from_slice(&allowed.stdout).unwrap();
    assert_eq!(allowed_json["status"], "completed");
    assert_eq!(allowed_json["allow_mutations"], true);
    assert_eq!(
        fs::read_to_string(fixture.root.join("created.txt")).unwrap(),
        "hi\n"
    );

    let grant_check_rt = tokio::runtime::Runtime::new().unwrap();
    let project_grants = grant_check_rt.block_on(async {
        let project = lh_core::bootstrap::open_project_database(&fixture.root);
        lh_core::bootstrap::open_project_grants(project)
            .grants()
            .await
            .unwrap()
    });
    assert!(project_grants.is_empty());

    let escalate_server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "w3".to_owned(),
                name: "write".to_owned(),
                args: serde_json::json!({ "path": "escalated.txt", "content": "no\n" }),
            },
            MockTurnReply::Text {
                text: "Escalated.".to_owned(),
                delay_ms: 0,
            },
        ],
        "REVIEW\nrisky write",
    );
    fixture.install_mock_provider(
        &escalate_server.base_url(),
        "[provider.auth]\nkind = \"none\"\n",
    );
    let escalated = fixture.run_exec(&["--json", "--allow-mutations", "Escalate"], None, &[]);
    assert_eq!(escalated.status.code(), Some(3));
    let escalated_json: Value = serde_json::from_slice(&escalated.stdout).unwrap();
    assert_eq!(escalated_json["status"], "approval_required");
    assert!(!fixture.root.join("escalated.txt").exists());
}

#[test]
fn exec_omits_ask_resumes_parent_and_rejects_child() {
    let fixture = ExecFixture::new("ask-resume");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "a1".to_owned(),
                name: "ask".to_owned(),
                args: serde_json::json!({
                    "questions": [{
                        "question": "Select environment",
                        "options": [{ "label": "staging" }, { "label": "prod" }],
                        "allow_freeform": false
                    }]
                }),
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
    fixture.install_mock_provider(&server.base_url(), "[provider.auth]\nkind = \"none\"\n");
    fixture.configure_model("mock/m1");

    let asked = fixture.run_exec(&["--json", "Deploy app"], None, &[]);
    assert_eq!(asked.status.code(), Some(0));
    let asked_json: Value = serde_json::from_slice(&asked.stdout).unwrap();
    assert_eq!(asked_json["status"], "completed");
    assert!(asked_json.get("pending_question").is_none());
    let session_id = asked_json["session_id"].as_str().unwrap();
    let bodies: Vec<Value> = server
        .recorded_requests()
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    let first_tools = bodies[0]["tools"].as_array().unwrap();
    assert!(
        first_tools
            .iter()
            .all(|tool| tool["function"]["name"] != "ask"),
        "headless exec must not advertise ask: {first_tools:?}"
    );
    let second_messages = bodies[1]["messages"].as_array().unwrap();
    assert!(
        second_messages.iter().any(|message| {
            message["role"] == "tool"
                && message["tool_call_id"] == "a1"
                && message["content"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("unknown tool ask")
        }),
        "paired ask output should report the omitted tool: {second_messages:?}"
    );

    let resumed = fixture.run_exec(&["--json", "--session", session_id, "staging"], None, &[]);
    assert_eq!(resumed.status.code(), Some(0));
    let resumed_json: Value = serde_json::from_slice(&resumed.stdout).unwrap();
    assert_eq!(resumed_json["status"], "completed");
    assert_eq!(resumed_json["final_text"], "Resumed with staging.");

    let child_id = "child-only-1";
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let dir = lh_core::sessions_directory(&fixture.root);
        drop(
            lh_core::bootstrap::open_session(
                &dir,
                &lh_core::SessionId::new(child_id).unwrap(),
                lh_core::TimestampMs(1),
            )
            .await
            .unwrap(),
        );
        let parent_col = lh_core::SessionId::new(session_id).unwrap();
        let child_db_path = dir.join(format!("{child_id}.db"));
        assert!(child_db_path.exists());
        let ro = lh_core::bootstrap::open_read_only_existing_session(
            &fixture.root,
            &lh_core::SessionId::new(child_id).unwrap(),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(ro.metadata().await.unwrap().parent, None);
        drop(ro);
        let raw = turso::Builder::new_local(child_db_path.to_str().unwrap())
            .build()
            .await
            .unwrap()
            .connect()
            .unwrap();
        raw.execute(
            "UPDATE session_metadata SET parent_session_id = ?",
            [parent_col.as_str()],
        )
        .await
        .unwrap();
        drop(raw);
    });

    let rejected_child = fixture.run_exec(&["--json", "--session", child_id, "hi"], None, &[]);
    assert_eq!(rejected_child.status.code(), Some(2));
}

#[cfg(unix)]
#[test]
fn exec_interrupt_and_secret_redaction_work_cleanly() {
    let fixture = ExecFixture::new("interrupt-secret");
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "slow done".to_owned(),
            delay_ms: 4000,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(
        &server.base_url(),
        "[provider.auth]\nkind = \"api-key\"\nenv_var = \"LH_TEST_SECRET_ENV\"\n",
    );
    fixture.configure_model("mock/m1");

    let child = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "Wait and interrupt"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .env("LH_TEST_SECRET_ENV", "sk-secret-never-leak-98765")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    server.wait_for_request(Duration::from_secs(10));
    thread::sleep(Duration::from_millis(50));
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
    let parsed: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(parsed["status"], "interrupted");
}

#[test]
fn exec_recovers_from_malformed_tool_arguments() {
    let fixture = ExecFixture::new("malformed-recovery");
    fs::write(fixture.root.join("marker.txt"), "marker-present\n").unwrap();
    let read_arguments = "{\n    \"path\": \"marker.txt\"\n}";
    let malformed_write = "{\"path\":\"wrong.txt\",\"content\":\"not written\"";
    let frame = serde_json::json!({
        "choices": [{
            "delta": {
                "tool_calls": [
                    {
                        "index": 0,
                        "id": "malformed-ask",
                        "function": { "name": "ask", "arguments": "" }
                    },
                    {
                        "index": 1,
                        "id": "malformed-write",
                        "function": { "name": "write", "arguments": malformed_write }
                    },
                    {
                        "index": 2,
                        "id": "valid-read",
                        "function": { "name": "read", "arguments": read_arguments }
                    }
                ]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": { "prompt_tokens": 20, "completion_tokens": 8 }
    });
    let first_sse = format!("data: {frame}\n\ndata: [DONE]\n\n");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: first_sse,
            },
            MockTurnReply::Text {
                text: "Recovered safely.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "Resume recovered safely.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url(), "[provider.auth]\nkind = \"none\"\n");
    fixture.configure_model("mock/m1");

    let first = fixture.run_exec(
        &[
            "--json",
            "--allow-mutations",
            "Recover from malformed calls",
        ],
        None,
        &[],
    );
    assert_eq!(
        first.status.code(),
        Some(0),
        "malformed recovery exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&first.stdout),
        String::from_utf8_lossy(&first.stderr)
    );
    let first_json: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(first_json["status"], "completed");
    assert_eq!(first_json["final_text"], "Recovered safely.");
    assert!(
        !fixture.root.join("wrong.txt").exists(),
        "malformed write must not execute even with --allow-mutations"
    );
    let session_id = first_json["session_id"].as_str().unwrap();

    let resumed = fixture.run_exec(&["--json", "--session", session_id, "Continue"], None, &[]);
    assert_eq!(
        resumed.status.code(),
        Some(0),
        "resume after malformed recovery failed: stdout={} stderr={}",
        String::from_utf8_lossy(&resumed.stdout),
        String::from_utf8_lossy(&resumed.stderr)
    );
    let resumed_json: Value = serde_json::from_slice(&resumed.stdout).unwrap();
    assert_eq!(resumed_json["final_text"], "Resume recovered safely.");

    let bodies: Vec<Value> = server
        .recorded_requests()
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    assert_eq!(bodies.len(), 3, "recorded bodies: {bodies:?}");
    for body_index in [1, 2] {
        let messages = bodies[body_index]["messages"].as_array().unwrap();
        for (call_id, expected_arguments) in [
            ("malformed-ask", "{}"),
            ("malformed-write", "{}"),
            ("valid-read", read_arguments),
        ] {
            let call = messages
                .iter()
                .flat_map(|message| {
                    message
                        .get("tool_calls")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                })
                .find(|call| call["id"] == call_id)
                .unwrap_or_else(|| panic!("missing replayed call {call_id}: {messages:?}"));
            assert_eq!(
                call["function"]["arguments"].as_str().unwrap(),
                expected_arguments,
                "request {body_index} replay for {call_id}"
            );
        }
        for call_id in ["malformed-ask", "malformed-write"] {
            assert!(
                messages.iter().any(|message| {
                    message["role"] == "tool"
                        && message["tool_call_id"] == call_id
                        && message["content"]
                            .as_str()
                            .unwrap_or_default()
                            .contains("Tool call rejected: arguments are missing or malformed JSON")
                }),
                "request {body_index} lost malformed rejection for {call_id}: {messages:?}"
            );
        }
        assert!(
            messages.iter().any(|message| {
                message["role"] == "tool"
                    && message["tool_call_id"] == "valid-read"
                    && message["content"]
                        .as_str()
                        .unwrap_or_default()
                        .contains("marker-present")
            }),
            "request {body_index} lost valid read output: {messages:?}"
        );
    }
}

#[test]
fn exec_replays_malformed_responses_arguments_as_empty_object() {
    let fixture = ExecFixture::new("responses-malformed");
    let malformed_arguments = "{\"path\":\"responses-marker.txt\"";
    let function_done = serde_json::json!({
        "type": "response.output_item.done",
        "item": {
            "type": "function_call",
            "call_id": "responses-malformed-read",
            "name": "read",
            "arguments": malformed_arguments
        }
    });
    let first_completed = serde_json::json!({
        "type": "response.completed",
        "response": {
            "usage": {
                "input_tokens": 20,
                "output_tokens": 8
            }
        }
    });
    let message_done = serde_json::json!({
        "type": "response.output_item.done",
        "item": {
            "type": "message",
            "role": "assistant",
            "content": [{ "type": "output_text", "text": "Responses recovered." }]
        }
    });
    let second_completed = serde_json::json!({
        "type": "response.completed",
        "response": {
            "usage": {
                "input_tokens": 24,
                "output_tokens": 4
            }
        }
    });
    let first_sse = format!("data: {function_done}\n\ndata: {first_completed}\n\ndata: [DONE]\n\n");
    let second_sse =
        format!("data: {message_done}\n\ndata: {second_completed}\n\ndata: [DONE]\n\n");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: first_sse,
            },
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: second_sse,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider_for(
        &server.base_url(),
        "[provider.auth]\nkind = \"none\"\n",
        "responses",
    );
    fixture.configure_model("mock/m1");

    let output = fixture.run_exec(&["--json", "Recover responses replay"], None, &[]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "responses malformed recovery failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(parsed["final_text"], "Responses recovered.");
    let bodies: Vec<Value> = server
        .recorded_requests()
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    assert_eq!(bodies.len(), 2, "responses recorded bodies: {bodies:?}");
    let input = bodies[1]["input"].as_array().unwrap();
    let call = input
        .iter()
        .find(|item| item["type"] == "function_call")
        .unwrap_or_else(|| panic!("missing function_call replay: {input:?}"));
    assert_eq!(call["call_id"], "responses-malformed-read");
    assert_eq!(call["arguments"], "{}");
    let output_item = input
        .iter()
        .find(|item| item["type"] == "function_call_output")
        .unwrap_or_else(|| panic!("missing function_call_output replay: {input:?}"));
    assert_eq!(output_item["call_id"], "responses-malformed-read");
    assert!(
        output_item["output"]
            .as_str()
            .unwrap_or_default()
            .contains("Tool call rejected: arguments are missing or malformed JSON"),
        "malformed output missing: {output_item:?}"
    );
}

#[test]
fn exec_replays_native_thinking_to_its_source_model_only() {
    let fixture = ExecFixture::new("reasoning-replay");
    fs::write(fixture.root.join("note.txt"), "alpha line\n").unwrap();
    fs::write(fixture.root.join("second.txt"), "beta line\n").unwrap();

    let frame1 = serde_json::json!({
        "choices": [{
            "delta": {
                "reasoning": "DUPLICATE_VISIBLE_THOUGHT",
                "reasoning_details": [
                    {
                        "type": "reasoning.text",
                        "index": 0,
                        "id": "summary-a",
                        "text": "first "
                    },
                    {
                        "type": "reasoning.encrypted",
                        "index": 1,
                        "id": "opaque-a",
                        "data": "opaque-bytes"
                    }
                ]
            },
            "finish_reason": Value::Null
        }]
    });
    let frame2 = serde_json::json!({
        "choices": [{
            "delta": {
                "reasoning_details": [
                    {
                        "type": "reasoning.text",
                        "index": 0,
                        "id": "summary-a",
                        "text": "second",
                        "signature": "signed-detail"
                    },
                    {
                        "type": "reasoning.text",
                        "index": 2,
                        "id": "summary-b",
                        "text": "Independent."
                    }
                ]
            },
            "finish_reason": Value::Null
        }]
    });
    let frame3 = serde_json::json!({
        "choices": [{
            "delta": {
                "content": "Let me check.",
                "tool_calls": [
                    {
                        "index": 0,
                        "id": "read-first",
                        "function": {
                            "name": "read",
                            "arguments": serde_json::json!({ "path": "note.txt" }).to_string()
                        }
                    },
                    {
                        "index": 1,
                        "id": "read-second",
                        "function": {
                            "name": "read",
                            "arguments": serde_json::json!({ "path": "second.txt" }).to_string()
                        }
                    }
                ]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": { "prompt_tokens": 20, "completion_tokens": 9 }
    });
    let first_sse =
        format!("data: {frame1}\n\ndata: {frame2}\n\ndata: {frame3}\n\ndata: [DONE]\n\n");
    let second_json = serde_json::json!({
        "choices": [{
            "message": {
                "role": "assistant",
                "content": "Files read.",
                "reasoning": Value::Null,
                "reasoning_content": Value::Null,
                "reasoning_text": "RAW_REPLAY"
            },
            "finish_reason": "stop"
        }],
        "usage": { "prompt_tokens": 24, "completion_tokens": 4 }
    })
    .to_string();

    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: first_sse,
            },
            MockTurnReply::Raw {
                content_type: "application/json",
                payload: second_json,
            },
            MockTurnReply::Text {
                text: "Same model continued.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "Other model continued.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url(), "[provider.auth]\nkind = \"none\"\n");
    fixture.configure_model("mock/m1");

    let first = fixture.run_exec(&["--json", "Read both files"], None, &[]);
    assert_eq!(
        first.status.code(),
        Some(0),
        "first exec failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_json: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(first_json["status"], "completed");
    assert_eq!(first_json["final_text"], "Files read.");
    let session_id = first_json["session_id"].as_str().unwrap();

    let same = fixture.run_exec(
        &[
            "--json",
            "--session",
            session_id,
            "Continue with same model",
        ],
        None,
        &[],
    );
    assert_eq!(
        same.status.code(),
        Some(0),
        "same-model exec failed: {}",
        String::from_utf8_lossy(&same.stderr)
    );
    let same_json: Value = serde_json::from_slice(&same.stdout).unwrap();
    assert_eq!(same_json["status"], "completed");
    assert_eq!(same_json["final_text"], "Same model continued.");

    let other = fixture.run_exec(
        &[
            "--json",
            "--session",
            session_id,
            "--model",
            "mock/m2",
            "Continue with another model",
        ],
        None,
        &[],
    );
    assert_eq!(
        other.status.code(),
        Some(0),
        "other-model exec failed: {}",
        String::from_utf8_lossy(&other.stderr)
    );
    let other_json: Value = serde_json::from_slice(&other.stdout).unwrap();
    assert_eq!(other_json["status"], "completed");
    assert_eq!(other_json["final_text"], "Other model continued.");

    let bodies: Vec<Value> = server
        .recorded_requests()
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    assert_eq!(bodies.len(), 4, "recorded bodies: {bodies:?}");
    let reasoning_keys = [
        "reasoning",
        "reasoning_content",
        "reasoning_text",
        "reasoning_details",
        "reasoning_opaque",
    ];

    let initial_messages = bodies[0]["messages"].as_array().unwrap();
    for message in initial_messages {
        for key in reasoning_keys {
            assert!(
                message.get(key).is_none(),
                "initial request unexpectedly contains {key}: {message}"
            );
        }
    }

    let same_messages = bodies[1]["messages"].as_array().unwrap();
    let call_positions: Vec<usize> = same_messages
        .iter()
        .enumerate()
        .filter_map(|(index, message)| {
            let ids: Vec<&str> = message
                .get("tool_calls")?
                .as_array()?
                .iter()
                .filter_map(|call| call.get("id").and_then(Value::as_str))
                .collect();
            (ids == ["read-first", "read-second"]).then_some(index)
        })
        .collect();
    assert_eq!(
        call_positions.len(),
        1,
        "same-model messages: {same_messages:?}"
    );
    let call_position = call_positions[0];
    let reasoning_turn = &same_messages[call_position];
    assert_eq!(reasoning_turn["role"], "assistant");
    assert_eq!(reasoning_turn["content"], "Let me check.");
    assert_eq!(
        reasoning_turn["reasoning_details"],
        serde_json::json!([
            {
                "type": "reasoning.text",
                "index": 0,
                "id": "summary-a",
                "text": "first second",
                "signature": "signed-detail"
            },
            {
                "type": "reasoning.encrypted",
                "index": 1,
                "id": "opaque-a",
                "data": "opaque-bytes"
            },
            {
                "type": "reasoning.text",
                "index": 2,
                "id": "summary-b",
                "text": "Independent."
            }
        ])
    );
    for key in [
        "reasoning",
        "reasoning_content",
        "reasoning_text",
        "reasoning_opaque",
    ] {
        assert!(
            reasoning_turn.get(key).is_none(),
            "structured replay unexpectedly contains {key}: {reasoning_turn}"
        );
    }
    assert_eq!(same_messages[call_position + 1]["role"], "tool");
    assert_eq!(
        same_messages[call_position + 1]["tool_call_id"],
        "read-first"
    );
    assert_eq!(same_messages[call_position + 2]["role"], "tool");
    assert_eq!(
        same_messages[call_position + 2]["tool_call_id"],
        "read-second"
    );

    let continued_messages = bodies[2]["messages"].as_array().unwrap();
    assert!(
        continued_messages.iter().any(|message| {
            message.get("reasoning_details") == Some(&reasoning_turn["reasoning_details"])
        }),
        "continued same-model request lost structured details: {continued_messages:?}"
    );
    let raw_turn = serde_json::json!({
        "role": "assistant",
        "content": "Files read.",
        "reasoning_text": "RAW_REPLAY"
    });
    assert!(
        continued_messages.contains(&raw_turn),
        "continued same-model request lost exact raw replay turn: {continued_messages:?}"
    );
    for message in continued_messages {
        if let Some(content) = message.get("content").and_then(Value::as_str) {
            assert!(!content.contains("RAW_REPLAY"));
            assert!(!content.contains("first second"));
            assert!(!content.contains("opaque-bytes"));
            assert!(!content.contains("DUPLICATE_VISIBLE_THOUGHT"));
        }
    }

    let assert_transcript_without_reasoning = |messages: &[Value], context: &str| {
        assert!(
            messages.iter().any(|message| {
                message.get("role").and_then(Value::as_str) == Some("assistant")
                    && message.get("content").and_then(Value::as_str) == Some("Files read.")
            }),
            "{context} request lost ordinary assistant text: {messages:?}"
        );
        for call_id in ["read-first", "read-second"] {
            assert!(
                messages.iter().any(|message| {
                    message.get("role").and_then(Value::as_str) == Some("tool")
                        && message.get("tool_call_id").and_then(Value::as_str) == Some(call_id)
                }),
                "{context} request lost tool outcome {call_id}: {messages:?}"
            );
        }
        for message in messages
            .iter()
            .filter(|message| message.get("role").and_then(Value::as_str) == Some("assistant"))
        {
            for key in reasoning_keys {
                assert!(
                    message.get(key).is_none(),
                    "{context} assistant unexpectedly contains {key}: {message}"
                );
            }
        }
    };

    assert_eq!(bodies[3]["model"], "m2");
    let other_messages = bodies[3]["messages"].as_array().unwrap();
    assert_transcript_without_reasoning(other_messages, "other-model");

    let replacement = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "Replacement endpoint continued.".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    fixture.install_mock_provider(
        &replacement.base_url(),
        "[provider.auth]\nkind = \"none\"\n",
    );
    let replacement_run = fixture.run_exec(
        &[
            "--json",
            "--session",
            session_id,
            "Continue at the replacement endpoint",
        ],
        None,
        &[],
    );
    assert_eq!(
        replacement_run.status.code(),
        Some(0),
        "replacement-endpoint exec failed: {}",
        String::from_utf8_lossy(&replacement_run.stderr)
    );
    let replacement_json: Value = serde_json::from_slice(&replacement_run.stdout).unwrap();
    assert_eq!(replacement_json["status"], "completed");
    assert_eq!(
        replacement_json["final_text"],
        "Replacement endpoint continued."
    );
    let replacement_bodies: Vec<Value> = replacement
        .recorded_requests()
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    assert_eq!(
        replacement_bodies.len(),
        1,
        "replacement recorded bodies: {replacement_bodies:?}"
    );
    assert_eq!(replacement_bodies[0]["model"], "m1");
    let replacement_messages = replacement_bodies[0]["messages"].as_array().unwrap();
    assert_transcript_without_reasoning(replacement_messages, "replacement-endpoint");
}

#[test]
fn exec_loads_explicit_ext_flag_tool() {
    let fixture = ExecFixture::new("explicit-ext");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "ext-call-1".to_owned(),
                name: "explicit_ping".to_owned(),
                args: serde_json::json!({ "word": "flag-works" }),
            },
            MockTurnReply::Text {
                text: "Explicit extension tool ran.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url(), "[provider.auth]\nkind = \"none\"\n");
    fixture.configure_model("mock/m1");

    let ext_dir = fixture.base.join("adhoc-ext");
    fs::create_dir_all(&ext_dir).unwrap();
    fs::write(
        ext_dir.join("extension.toml"),
        "name = \"adhoc\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n",
    )
    .unwrap();
    fs::write(
        ext_dir.join("main.lua"),
        r#"
register_tool(
    "explicit_ping",
    "Echoes the provided word",
    {
        type = "object",
        properties = { word = { type = "string" } },
        required = { "word" }
    },
    function(args)
        return "explicit-pong:" .. tostring(args.word or "")
    end
)
"#,
    )
    .unwrap();

    let output = fixture.run_exec(
        &[
            "--json",
            "--ext",
            ext_dir.to_str().unwrap(),
            "Call explicit_ping",
        ],
        None,
        &[],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "exec --ext failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(parsed["status"], "completed");
    assert_eq!(parsed["final_text"], "Explicit extension tool ran.");
    let all_requests = server.recorded_requests().join("\n");
    assert!(
        all_requests.contains("explicit-pong:flag-works"),
        "explicit --ext tool output reached the model: {all_requests}"
    );
}

#[test]
fn exec_responses_streams_persists_replays_reasoning_and_logs_protocol() {
    let fixture = ExecFixture::new("responses-reasoning");
    let first_sse = format!(
        "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({
            "type": "response.output_item.added",
            "output_index": 0,
            "item": { "id": "rs_open_1", "type": "reasoning", "summary": [], "content": [] }
        }),
        serde_json::json!({
            "type": "response.reasoning_text.delta",
            "output_index": 0,
            "item_id": "rs_open_1",
            "delta": "Checking workspace files."
        }),
        serde_json::json!({
            "type": "response.output_item.done",
            "output_index": 0,
            "item": {
                "id": "rs_open_1",
                "type": "reasoning",
                "summary": [],
                "content": [{ "type": "reasoning_text", "text": "Checking workspace files." }]
            }
        }),
        serde_json::json!({
            "type": "response.output_item.added",
            "output_index": 1,
            "item": {
                "id": "fc_1",
                "type": "function_call",
                "call_id": "call-1",
                "name": "read",
                "arguments": ""
            }
        }),
        serde_json::json!({
            "type": "response.function_call_arguments.delta",
            "output_index": 1,
            "delta": "{\"path\":\"AGENTS.md\"}"
        }),
        serde_json::json!({
            "type": "response.output_item.done",
            "output_index": 1,
            "item": {
                "id": "fc_1",
                "type": "function_call",
                "call_id": "call-1",
                "name": "read",
                "arguments": "{\"path\":\"AGENTS.md\"}"
            }
        }),
        serde_json::json!({
            "type": "response.completed",
            "response": {
                "usage": {
                    "input_tokens": 30,
                    "output_tokens": 20,
                    "output_tokens_details": { "reasoning_tokens": 12 }
                }
            }
        }),
    );
    let second_sse = format!(
        "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({
            "type": "response.output_item.added",
            "output_index": 0,
            "item": { "id": "rs_enc_2", "type": "reasoning", "summary": [] }
        }),
        serde_json::json!({
            "type": "response.reasoning_summary_text.delta",
            "output_index": 0,
            "item_id": "rs_enc_2",
            "delta": "Part one."
        }),
        serde_json::json!({
            "type": "response.reasoning_summary_part.done",
            "output_index": 0,
            "item_id": "rs_enc_2"
        }),
        serde_json::json!({
            "type": "response.reasoning_summary_text.delta",
            "output_index": 0,
            "item_id": "rs_enc_2",
            "delta": "Part two."
        }),
        serde_json::json!({
            "type": "response.output_item.done",
            "output_index": 0,
            "item": {
                "id": "rs_enc_2",
                "type": "reasoning",
                "summary": [
                    { "type": "summary_text", "text": "Part one." },
                    { "type": "summary_text", "text": "Part two." }
                ]
            }
        }),
        serde_json::json!({
            "type": "response.output_text.delta",
            "delta": "All inspected."
        }),
        serde_json::json!({
            "type": "response.output_item.done",
            "output_index": 1,
            "item": {
                "type": "message",
                "role": "assistant",
                "content": [{ "type": "output_text", "text": "All inspected." }]
            }
        }),
        serde_json::json!({
            "type": "response.completed",
            "response": {
                "output": [
                    {
                        "id": "rs_enc_2",
                        "type": "reasoning",
                        "encrypted_content": "enc-backfill-2"
                    }
                ],
                "usage": {
                    "input_tokens": 50,
                    "output_tokens": 18,
                    "output_tokens_details": { "reasoning_tokens": 8 }
                }
            }
        }),
    );
    let third_sse = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({
            "type": "response.output_item.done",
            "output_index": 0,
            "item": {
                "type": "message",
                "role": "assistant",
                "content": [{ "type": "output_text", "text": "Follow-up done." }]
            }
        }),
        serde_json::json!({
            "type": "response.completed",
            "response": { "usage": { "input_tokens": 60, "output_tokens": 5 } }
        }),
    );
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: first_sse,
            },
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: second_sse,
            },
            MockTurnReply::Raw {
                content_type: "text/event-stream",
                payload: third_sse,
            },
        ],
        "ALLOW",
    );
    let ext_src = fixture.base.join("mock-responses-reasoning-ext");
    fs::create_dir_all(&ext_src).unwrap();
    fs::write(
        ext_src.join("extension.toml"),
        format!(
            "name = \"mockresp\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"{}\"\nformat = \"responses\"\n[provider.auth]\nkind = \"none\"\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\nthinking_levels = [\"low\", \"medium\", \"high\"]\nthinking_style = \"effort\"\n",
            server.base_url()
        ),
    )
    .unwrap();
    fs::write(ext_src.join("main.lua"), "").unwrap();
    let install_out = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["install", ext_src.to_str().unwrap()])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .output()
        .unwrap();
    assert!(
        install_out.status.success(),
        "install mockresp failed: {}",
        String::from_utf8_lossy(&install_out.stderr)
    );
    fixture.configure_model("mock/m1");
    fixture.configure_key("thinking", "1");

    let first_run = fixture.run_exec(&["--json", "Inspect AGENTS.md"], None, &[]);
    assert_eq!(
        first_run.status.code(),
        Some(0),
        "first responses run failed: stdout={} stderr={}",
        String::from_utf8_lossy(&first_run.stdout),
        String::from_utf8_lossy(&first_run.stderr)
    );
    let first_json: Value = serde_json::from_slice(&first_run.stdout).unwrap();
    assert_eq!(first_json["final_text"], "All inspected.");
    let session_id = first_json["session_id"].as_str().unwrap();

    let follow_up = fixture.run_exec(
        &["--json", "--session", session_id, "Continue"],
        None,
        &[],
    );
    assert_eq!(
        follow_up.status.code(),
        Some(0),
        "follow-up responses run failed: stdout={} stderr={}",
        String::from_utf8_lossy(&follow_up.stdout),
        String::from_utf8_lossy(&follow_up.stderr)
    );

    let bodies: Vec<Value> = server
        .recorded_requests()
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    assert_eq!(bodies.len(), 3, "recorded bodies: {bodies:?}");
    assert_eq!(
        bodies[0]["reasoning"],
        serde_json::json!({ "effort": "high", "summary": "auto" })
    );
    assert_eq!(
        bodies[0]["include"],
        serde_json::json!(["reasoning.encrypted_content"])
    );

    let second_input = bodies[1]["input"].as_array().unwrap();
    let replayed_open = second_input
        .iter()
        .find(|item| item["type"] == "reasoning" && item["id"] == "rs_open_1")
        .unwrap_or_else(|| panic!("missing replayed open reasoning item: {second_input:?}"));
    assert_eq!(
        replayed_open,
        &serde_json::json!({
            "type": "reasoning",
            "id": "rs_open_1",
            "summary": [],
            "content": [{ "type": "reasoning_text", "text": "Checking workspace files." }]
        })
    );

    let third_input = bodies[2]["input"].as_array().unwrap();
    let replayed_enc = third_input
        .iter()
        .find(|item| item["type"] == "reasoning" && item["id"] == "rs_enc_2")
        .unwrap_or_else(|| panic!("missing backfilled encrypted reasoning item: {third_input:?}"));
    assert_eq!(
        replayed_enc,
        &serde_json::json!({
            "type": "reasoning",
            "id": "rs_enc_2",
            "summary": [
                { "type": "summary_text", "text": "Part one." },
                { "type": "summary_text", "text": "Part two." }
            ],
            "encrypted_content": "enc-backfill-2"
        })
    );

    let debug_path = fixture
        .root
        .join(".agents")
        .join("sessions")
        .join(session_id)
        .join("debug.jsonl");
    let debug_lines = fs::read_to_string(&debug_path).unwrap();
    let provider_events: Vec<Value> = debug_lines
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|event| event["kind"] == "provider_requested")
        .collect();
    assert!(
        provider_events.len() >= 3,
        "expected provider_requested events in debug.jsonl: {provider_events:?}"
    );
    for event in &provider_events {
        assert_eq!(event["protocol"], "responses");
        assert_eq!(event["thinking_level"], "high");
    }
}
