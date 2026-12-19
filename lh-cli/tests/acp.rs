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
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use futures_util::future::join_all;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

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
}

struct MockLlmServer {
    port: u16,
    shutdown: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<String>>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockLlmServer {
    fn start(turns: Vec<MockTurnReply>, review_reply: &str) -> Self {
        Self::start_with_catalog(turns, review_reply, None)
    }

    fn start_with_catalog(
        turns: Vec<MockTurnReply>,
        review_reply: &str,
        catalog: Option<Value>,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock llm");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let shutdown = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let queue = Arc::new(Mutex::new(VecDeque::from(turns)));
        let review_text = Arc::new(review_reply.to_owned());
        let catalog = Arc::new(catalog.map(|body| body.to_string()));
        let flag = Arc::clone(&shutdown);
        let req_log = Arc::clone(&requests);
        let handle = thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        let queue = Arc::clone(&queue);
                        let review_text = Arc::clone(&review_text);
                        let catalog = Arc::clone(&catalog);
                        let req_log = Arc::clone(&req_log);
                        thread::spawn(move || {
                            serve_http(stream, &queue, &review_text, &req_log, &catalog)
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
    requests: &Mutex<Vec<String>>,
    catalog: &Option<String>,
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
    let request_line = header_end
        .and_then(|end| {
            String::from_utf8_lossy(&buf[..end])
                .lines()
                .next()
                .map(str::to_owned)
        })
        .unwrap_or_default();
    if request_line.starts_with("GET /catalog")
        && let Some(payload) = catalog
    {
        write_http(&mut stream, "application/json", payload);
        return;
    }
    let body_bytes = header_end
        .map(|end| &buf[end..buf.len().min(end + content_length)])
        .unwrap_or(&[]);
    let body: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
    requests.lock().unwrap().push(body.to_string());
    if body.to_string().contains("command approval reviewer") {
        let payload = json!({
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
            text: "ok".to_owned(),
            delay_ms: 0,
        });
    match reply {
        MockTurnReply::Text { text, delay_ms } => {
            if delay_ms > 0 {
                thread::sleep(Duration::from_millis(delay_ms));
            }
            let event1 = json!({
                "choices": [{ "delta": { "content": text }, "finish_reason": Value::Null }]
            });
            let event2 = json!({
                "choices": [{ "delta": {}, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 10, "completion_tokens": 4 }
            });
            let sse = format!("data: {event1}\n\ndata: {event2}\n\ndata: [DONE]\n\n");
            write_http(&mut stream, "text/event-stream", &sse);
        }
        MockTurnReply::ToolCall {
            call_id,
            name,
            args,
        } => {
            let event1 = json!({
                "choices": [{
                    "delta": {
                        "tool_calls": [{
                            "index": 0,
                            "id": call_id,
                            "function": { "name": name, "arguments": args.to_string() }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }],
                "usage": { "prompt_tokens": 11, "completion_tokens": 5 }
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

struct AcpFixture {
    base: PathBuf,
    root: PathBuf,
    home: PathBuf,
}

impl AcpFixture {
    fn new(tag: &str) -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "lh-acp-{tag}-{}-{time}-{serial}",
            std::process::id()
        ));
        let root = base.join("project");
        let home = base.join("home");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::write(root.join("AGENTS.md"), "# test\n").unwrap();
        Self { base, root, home }
    }

    fn install_mock_provider(&self, base_url: &str) {
        self.install_provider(
            "mockprov",
            "mock",
            base_url,
            "[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\nthinking_levels = [\"low\", \"medium\", \"high\"]\n[[provider.models]]\nid = \"m2\"\ncontext_window = 32768\ninput_image = false\n",
            None,
        );
    }

    fn install_provider(
        &self,
        extension_name: &str,
        provider_id: &str,
        base_url: &str,
        models_toml: &str,
        catalog_path: Option<&str>,
    ) {
        let ext_src = self.base.join(format!("{extension_name}-ext"));
        fs::create_dir_all(&ext_src).unwrap();
        let catalog_url = catalog_path
            .map(|path| format!("catalog_url = \"{base_url}{path}\"\n"))
            .unwrap_or_default();
        fs::write(
            ext_src.join("extension.toml"),
            format!(
                "name = \"{extension_name}\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n\n[provider]\nid = \"{provider_id}\"\nbase_url = \"{base_url}\"\n{catalog_url}format = \"chat-completions\"\n[provider.auth]\nkind = \"none\"\n{models_toml}"
            ),
        )
        .unwrap();
        fs::write(ext_src.join("main.lua"), "").unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_lh"))
            .args(["install", ext_src.to_str().unwrap()])
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "install {extension_name}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    async fn configure_model(&self, model: &str) {
        lh_core::ensure_state_tree(&self.root).unwrap();
        let project = lh_core::bootstrap::open_project_database(&self.root);
        let user = lh_core::bootstrap::open_user_database(&self.home);
        let mut writer = lh_core::bootstrap::open_configuration_writer(project, user, Vec::new())
            .await
            .unwrap();
        writer
            .set(
                "model",
                model,
                lh_core::WriteScope::Project,
                lh_core::TimestampMs(1),
            )
            .await
            .unwrap();
    }
}

impl Drop for AcpFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

struct AcpClient {
    child: tokio::process::Child,
    stdin: tokio::process::ChildStdin,
    lines: tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    next_id: u64,
    updates: Vec<Value>,
}

impl AcpClient {
    async fn spawn(fixture: &AcpFixture) -> Self {
        let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_lh"))
            .arg("acp")
            .current_dir(&fixture.root)
            .env("HOME", &fixture.home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let lines = BufReader::new(stdout).lines();
        Self {
            child,
            stdin,
            lines,
            next_id: 0,
            updates: Vec::new(),
        }
    }

    async fn send_raw(&mut self, msg: &Value) {
        let line = serde_json::to_string(msg).unwrap();
        self.stdin.write_all(line.as_bytes()).await.unwrap();
        self.stdin.write_all(b"\n").await.unwrap();
        self.stdin.flush().await.unwrap();
    }

    async fn send_request(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        self.send_raw(&req).await;
        id
    }

    async fn send_notification(&mut self, method: &str, params: Value) {
        let notif = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        self.send_raw(&notif).await;
    }

    async fn read_message(&mut self) -> Value {
        let line = tokio::time::timeout(Duration::from_secs(10), self.lines.next_line())
            .await
            .expect("timed out waiting for ACP output")
            .unwrap()
            .expect("unexpected EOF on ACP stdout");
        assert!(!line.contains('\x1b'), "ANSI leak on ACP stdout: {line}");
        serde_json::from_str(&line).unwrap()
    }

    async fn call<F>(&mut self, method: &str, params: Value, mut on_server_req: F) -> Value
    where
        F: FnMut(&str, &Value) -> Value,
    {
        let id = self.send_request(method, params).await;
        self.wait_for_id(id, &mut on_server_req).await
    }

    async fn wait_for_id<F>(&mut self, id: u64, on_server_req: &mut F) -> Value
    where
        F: FnMut(&str, &Value) -> Value,
    {
        loop {
            let msg = self.read_message().await;
            if msg.get("id").and_then(Value::as_u64) == Some(id) && msg.get("method").is_none() {
                return msg;
            }
            if let Some(method) = msg.get("method").and_then(Value::as_str) {
                if let Some(req_id) = msg.get("id") {
                    let result = on_server_req(method, &msg["params"]);
                    let resp = json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": result,
                    });
                    self.send_raw(&resp).await;
                } else {
                    self.updates.push(msg);
                }
            }
        }
    }

    async fn wait_for_update<P, F>(&mut self, mut predicate: P, mut on_server_req: F) -> Value
    where
        P: FnMut(&Value) -> bool,
        F: FnMut(&str, &Value) -> Value,
    {
        if let Some(pos) = self.updates.iter().position(&mut predicate) {
            return self.updates.remove(pos);
        }
        loop {
            let msg = self.read_message().await;
            if let Some(method) = msg.get("method").and_then(Value::as_str) {
                if let Some(req_id) = msg.get("id") {
                    let result = on_server_req(method, &msg["params"]);
                    let resp = json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": result,
                    });
                    self.send_raw(&resp).await;
                } else if predicate(&msg) {
                    return msg;
                } else {
                    self.updates.push(msg);
                }
            }
        }
    }
}

#[tokio::test]
async fn acp_v1_lifecycle_permissions_elicitation_modes_plan_and_load_replay() {
    let fixture = AcpFixture::new("v1");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "p1".to_owned(),
                name: "plan".to_owned(),
                args: json!({
                    "entries": [{"content": "Ask then write", "priority": "high", "status": "in_progress"}]
                }),
            },
            MockTurnReply::ToolCall {
                call_id: "a1".to_owned(),
                name: "ask".to_owned(),
                args: json!({
                    "questions": [
                        {
                            "question": "Which color?",
                            "options": [
                                { "label": "blue", "description": "Use the existing blue path." },
                                { "label": "red", "description": "Switch to the red path." }
                            ]
                        },
                        {
                            "question": "Which checks?",
                            "options": [
                                { "label": "lint", "description": "Run static checks." },
                                { "label": "tests", "description": "Run executable checks." }
                            ],
                            "allow_multiple": true,
                            "allow_freeform": false
                        }
                    ]
                }),
            },
            MockTurnReply::ToolCall {
                call_id: "w1".to_owned(),
                name: "write".to_owned(),
                args: json!({ "path": "v1.txt", "content": "blue\n" }),
            },
            MockTurnReply::ToolCall {
                call_id: "w-deny".to_owned(),
                name: "write".to_owned(),
                args: json!({ "path": "v1-denied.txt", "content": "nope\n" }),
            },
            MockTurnReply::Text {
                text: "Done in v1.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::ToolCall {
                call_id: "b1".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": "touch flag" }),
            },
            MockTurnReply::ToolCall {
                call_id: "b2".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": "touch flag" }),
            },
            MockTurnReply::Text {
                text: "Used project grant.".to_owned(),
                delay_ms: 0,
            },
        ],
        "REVIEW\nneeds user decision",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    let init = client
        .call(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "auth": { "terminal": true },
                    "elicitation": { "form": {} },
                    "session": { "notices": {}, "compaction": {} }
                }
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(init["result"]["protocolVersion"], 1);
    assert_eq!(init["result"]["agentCapabilities"]["loadSession"], true);
    assert_eq!(
        init["result"]["agentCapabilities"]["mcpCapabilities"]["http"],
        false
    );
    assert_eq!(
        init["result"]["agentCapabilities"]["mcpCapabilities"]["sse"],
        false
    );
    assert_eq!(init["result"]["authMethods"][0]["id"], "login");
    assert_eq!(init["result"]["authMethods"][0]["args"], json!(["--login"]));

    let created = client
        .call(
            "session/new",
            json!({
                "cwd": fixture.root,
                "mcpServers": [{"name": "ignored", "command": "false", "args": [], "env": []}]
            }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    assert_eq!(created["result"]["modes"]["currentModeId"], "manual");

    let advertised = client
        .wait_for_update(
            |u| u["params"]["update"]["sessionUpdate"] == "available_commands_update",
            |_, _| json!({}),
        )
        .await;
    let advertised_names: Vec<&str> = advertised["params"]["update"]["availableCommands"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|cmd| cmd["name"].as_str())
        .collect();
    for expected in ["session", "reload", "skills", "config", "export"] {
        assert!(
            advertised_names.contains(&expected),
            "ACP advertises runnable command {expected}: {advertised_names:?}"
        );
    }
    for excluded in ["setup", "login", "resume", "new", "model", "effort"] {
        assert!(
            !advertised_names.contains(&excluded),
            "ACP omits TUI-only command {excluded}: {advertised_names:?}"
        );
    }

    let mut saw_perm_options = Vec::new();
    let mut saw_perm_shapes: Vec<(String, String, Vec<String>)> = Vec::new();
    let mut saw_elicitation = false;
    let prompt_resp = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "Run v1 flow" }]
            }),
            |method, params| match method {
                "elicitation/create" => {
                    saw_elicitation = true;
                    assert_eq!(params["message"], "Answer these questions.");
                    let schema = &params["requestedSchema"];
                    assert_eq!(schema["type"], "object");
                    let properties = schema["properties"].as_object().unwrap();
                    let first = &properties["question_1"];
                    assert_eq!(first["type"], "string");
                    assert_eq!(first["title"], "Which color?");
                    assert!(
                        first["oneOf"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|option| option["const"] == "blue"
                                && option["description"] == "Use the existing blue path."),
                        "first fixed options present: {first:?}"
                    );
                    assert_eq!(properties["question_1_other"]["type"], "string");
                    let second = &properties["question_2"];
                    assert_eq!(second["type"], "array");
                    assert_eq!(second["title"], "Which checks?");
                    assert_eq!(second["minItems"], 1);
                    assert!(
                        second["items"]["anyOf"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|option| option["const"] == "lint"),
                        "second multi-select options present: {second:?}"
                    );
                    assert!(properties.get("question_2_other").is_none());
                    assert_eq!(properties["question_1_note"]["type"], "string");
                    assert_eq!(properties["question_2_note"]["type"], "string");
                    json!({
                        "action": "accept",
                        "content": {
                            "question_1": "blue",
                            "question_2": ["lint"],
                            "question_2_note": "run lint first"
                        }
                    })
                }
                "session/request_permission" => {
                    saw_perm_options = params["options"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|o| o["optionId"].as_str().unwrap().to_owned())
                        .collect();
                    let raw = params["toolCall"]["rawInput"]["resource"]
                        .as_str()
                        .unwrap_or("");
                    saw_perm_shapes.push((
                        raw.to_owned(),
                        params["toolCall"]["kind"].as_str().unwrap_or("").to_owned(),
                        params["toolCall"]["locations"]
                            .as_array()
                            .map(|locations| {
                                locations
                                    .iter()
                                    .filter_map(|location| {
                                        location["path"].as_str().map(str::to_owned)
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    ));
                    if raw.contains("v1-denied") {
                        json!({ "outcome": { "outcome": "selected", "optionId": "reject_once" } })
                    } else {
                        json!({ "outcome": { "outcome": "selected", "optionId": "allow_session" } })
                    }
                }
                _ => json!({}),
            },
        )
        .await;
    assert_eq!(prompt_resp["result"]["stopReason"], "end_turn");
    assert!(saw_elicitation);
    let bodies: Vec<Value> = server
        .recorded_requests()
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    let answer_output = bodies
        .iter()
        .flat_map(|body| body["messages"].as_array().cloned().unwrap_or_default())
        .find_map(|message| {
            (message["role"] == "tool" && message["tool_call_id"] == "a1")
                .then(|| message["content"].as_str().unwrap_or_default().to_owned())
        })
        .unwrap_or_else(|| panic!("missing ask tool output in provider requests: {bodies:?}"));
    assert!(answer_output.contains("Q: Which color?\nA: blue"));
    assert!(answer_output.contains("Q: Which checks?\nA: lint"));
    assert!(answer_output.contains("Note: run lint first"));
    let write_shape = saw_perm_shapes
        .iter()
        .find(|(resource, _, _)| resource.contains("v1.txt"))
        .expect("write permission shape captured");
    assert_eq!(write_shape.1, "edit", "spec kind on write permission");
    assert!(
        write_shape
            .2
            .iter()
            .any(|path| path.ends_with("v1.txt") && std::path::Path::new(path).is_absolute()),
        "absolute write location present: {:?}",
        write_shape.2
    );
    assert!(saw_perm_options.contains(&"allow_once".to_owned()));
    assert!(saw_perm_options.contains(&"allow_session".to_owned()));
    assert!(saw_perm_options.contains(&"allow_project".to_owned()));
    assert!(saw_perm_options.contains(&"reject_once".to_owned()));
    assert_eq!(
        fs::read_to_string(fixture.root.join("v1.txt")).unwrap(),
        "blue\n"
    );
    assert!(!fixture.root.join("v1-denied.txt").exists());

    client
        .call(
            "session/set_mode",
            json!({ "sessionId": session_id, "modeId": "allow_edits" }),
            |_, _| json!({}),
        )
        .await;

    let mut perm_count = 0usize;
    let second_resp = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "Run touch twice" }]
            }),
            |method, _| {
                if method == "session/request_permission" {
                    perm_count += 1;
                    return json!({ "outcome": { "outcome": "selected", "optionId": "allow_project" } });
                }
                json!({})
            },
        )
        .await;
    assert_eq!(second_resp["result"]["stopReason"], "end_turn");
    assert_eq!(perm_count, 1);
    assert!(fixture.root.join("flag").exists());

    let set_mode = client
        .call(
            "session/set_mode",
            json!({ "sessionId": session_id, "modeId": "allow_edits" }),
            |_, _| json!({}),
        )
        .await;
    assert!(set_mode.get("error").is_none());

    let listed = client
        .call("session/list", json!({ "cwd": fixture.root }), |_, _| {
            json!({})
        })
        .await;
    assert!(
        listed["result"]["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["sessionId"] == session_id)
    );

    let occupied = client
        .call(
            "session/load",
            json!({ "sessionId": session_id, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(occupied.get("error").is_some());

    client
        .call(
            "session/close",
            json!({ "sessionId": session_id }),
            |_, _| json!({}),
        )
        .await;
    drop(client.stdin);
    let _ = client.child.wait().await;

    let project = lh_core::bootstrap::open_project_database(&fixture.root);
    let grants = lh_core::bootstrap::open_project_grants(project)
        .grants()
        .await
        .unwrap();
    assert!(!grants.is_empty());

    let mut reattached = AcpClient::spawn(&fixture).await;
    reattached
        .call(
            "initialize",
            json!({ "protocolVersion": 1, "clientCapabilities": {} }),
            |_, _| json!({}),
        )
        .await;
    let loaded = reattached
        .call(
            "session/load",
            json!({ "sessionId": session_id, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(loaded["result"]["modes"]["currentModeId"], "allow_edits");
    assert!(
        reattached
            .updates
            .iter()
            .any(|u| u["params"]["update"]["sessionUpdate"] == "plan")
    );
    assert!(
        reattached
            .updates
            .iter()
            .any(|u| u["params"]["update"]["sessionUpdate"] == "agent_message_chunk")
    );
    let child_id = "acp-child-1";
    let dir = lh_core::sessions_directory(&fixture.root);
    let dir_clone = dir.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let db = lh_core::bootstrap::open_session(
                &dir_clone,
                &lh_core::SessionId::new(child_id).unwrap(),
                lh_core::TimestampMs(1),
            )
            .await
            .unwrap();
            drop(db);
        });
    })
    .join()
    .unwrap();
    let child_db_path = dir.join(format!("{child_id}.db"));
    let raw = turso::Builder::new_local(child_db_path.to_str().unwrap())
        .build()
        .await
        .unwrap()
        .connect()
        .unwrap();
    raw.execute(
        "UPDATE session_metadata SET parent_session_id = ?",
        [session_id.as_str()],
    )
    .await
    .unwrap();
    drop(raw);
    let child_refused = reattached
        .call(
            "session/load",
            json!({ "sessionId": child_id, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(child_refused.get("error").is_some());
    let _ = reattached.child.kill().await;
}

#[tokio::test]
async fn acp_v2_baseline_held_prompts_cancel_elicitation_fail_closed_and_transport_loss() {
    let fixture = AcpFixture::new("v2");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "ask-no-cap".to_owned(),
                name: "ask".to_owned(),
                args: json!({ "questions": [{ "question": "Missing elicitation?" }] }),
            },
            MockTurnReply::Text {
                text: "First reply.".to_owned(),
                delay_ms: 250,
            },
            MockTurnReply::Text {
                text: "Held reply.".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::ToolCall {
                call_id: "w-drop".to_owned(),
                name: "write".to_owned(),
                args: json!({ "path": "dropped.txt", "content": "must not commit\n" }),
            },
            MockTurnReply::Text {
                text: "slow-cancel".to_owned(),
                delay_ms: 3000,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    let init = client
        .call(
            "initialize",
            json!({
                "protocolVersion": 2,
                "info": { "name": "test-client", "version": "1.0" },
                "capabilities": {},
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(init["result"]["protocolVersion"], 2);
    assert!(init["result"]["capabilities"]["session"].is_object());

    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let config_options = created["result"]["configOptions"].as_array().unwrap();
    assert!(
        config_options
            .iter()
            .any(|opt| opt["configId"] == "thought_level"),
        "v2 session/new exposes thought_level configOption: {config_options:?}"
    );

    let thought_cfg = client
        .call(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": "thought_level",
                "type": "id",
                "value": "high"
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        thought_cfg["result"]["configOptions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|opt| opt["configId"] == "thought_level" && opt["currentValue"] == "high"),
        "thought_level updates to high: {thought_cfg:?}"
    );

    let cfg_slash_id = client
        .send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "/config" }]
            }),
        )
        .await;
    client
        .wait_for_id(cfg_slash_id, &mut |_, _| json!({}))
        .await;
    client
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "state_update"
                    && u["params"]["update"]["state"] == "idle"
                    && u["params"]["update"]["stopReason"] == "end_turn"
            },
            |_, _| json!({}),
        )
        .await;
    let skills_slash_id = client
        .send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "/skills" }]
            }),
        )
        .await;
    client
        .wait_for_id(skills_slash_id, &mut |_, _| json!({}))
        .await;
    client
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "state_update"
                    && u["params"]["update"]["state"] == "idle"
                    && u["params"]["update"]["stopReason"] == "end_turn"
            },
            |_, _| json!({}),
        )
        .await;
    let reload_slash_id = client
        .send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "/reload" }]
            }),
        )
        .await;
    client
        .wait_for_id(reload_slash_id, &mut |_, _| json!({}))
        .await;
    client
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "state_update"
                    && u["params"]["update"]["state"] == "idle"
                    && u["params"]["update"]["stopReason"] == "end_turn"
            },
            |_, _| json!({}),
        )
        .await;
    let export_path = fixture.root.join("acp-export.md");
    let export_slash_id = client
        .send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": format!("/export {}", export_path.display()) }]
            }),
        )
        .await;
    client
        .wait_for_id(export_slash_id, &mut |_, _| json!({}))
        .await;
    client
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "state_update"
                    && u["params"]["update"]["state"] == "idle"
                    && u["params"]["update"]["stopReason"] == "end_turn"
            },
            |_, _| json!({}),
        )
        .await;
    assert!(
        export_path.is_file(),
        "ACP /export writes transcript file at {}",
        export_path.display()
    );

    let logout = client
        .call("auth/logout", json!({}), |_, _| json!({}))
        .await;
    assert!(
        logout.get("error").is_none(),
        "v2 auth/logout succeeds: {logout:?}"
    );

    let cfg = client
        .call(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": "model",
                "type": "id",
                "value": "mock/m2"
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        cfg["result"]["configOptions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|opt| opt["configId"] == "model" && opt["currentValue"] == "mock/m2")
    );

    let mut elicitation_sent = false;
    let first_id = client
        .send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "Prompt one" }]
            }),
        )
        .await;
    let first_resp = client
        .wait_for_id(first_id, &mut |method, _| {
            if method == "elicitation/create" {
                elicitation_sent = true;
            }
            json!({})
        })
        .await;
    assert!(first_resp["result"]["messageId"].as_str().is_some());

    let second_id = client
        .send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "Prompt two held" }]
            }),
        )
        .await;

    client
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "state_update"
                    && u["params"]["update"]["state"] == "idle"
                    && u["params"]["update"]["stopReason"] == "end_turn"
            },
            |_, _| json!({}),
        )
        .await;
    assert!(!elicitation_sent);

    let second_resp = client.wait_for_id(second_id, &mut |_, _| json!({})).await;
    assert!(second_resp["result"]["messageId"].as_str().is_some());
    client
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "state_update"
                    && u["params"]["update"]["state"] == "idle"
                    && u["params"]["update"]["stopReason"] == "end_turn"
            },
            |_, _| json!({}),
        )
        .await;

    let drop_prompt = client
        .send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "Trigger write then kill transport" }]
            }),
        )
        .await;
    client.wait_for_id(drop_prompt, &mut |_, _| json!({})).await;

    loop {
        let msg = client.read_message().await;
        if msg.get("method").and_then(Value::as_str) == Some("session/request_permission") {
            let tool_call = &msg["params"]["subject"]["toolCall"];
            assert_eq!(
                msg["params"]["subject"]["type"].as_str(),
                Some("tool_call"),
                "write permission uses tool_call subject: {msg}"
            );
            assert_eq!(
                tool_call["kind"].as_str(),
                Some("edit"),
                "spec kind on v2 write permission: {msg}"
            );
            assert!(
                tool_call["locations"]
                    .as_array()
                    .map(|locations| locations
                        .iter()
                        .filter_map(|location| location["path"].as_str())
                        .any(|path| {
                            path.ends_with("dropped.txt")
                                && std::path::Path::new(path).is_absolute()
                        }))
                    .unwrap_or(false),
                "absolute write location on v2 permission: {msg}"
            );
            drop(client.stdin);
            let _ = client.child.wait().await;
            break;
        }
    }
    assert!(!fixture.root.join("dropped.txt").exists());

    let mut resumed = AcpClient::spawn(&fixture).await;
    resumed
        .call(
            "initialize",
            json!({ "protocolVersion": 2, "info": { "name": "test-client", "version": "1.0" }, "capabilities": {} }),
            |_, _| json!({}),
        )
        .await;
    let res = resumed
        .call(
            "session/resume",
            json!({
                "sessionId": session_id,
                "cwd": fixture.root,
                "replayFrom": { "type": "start" }
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(res.get("error").is_none());
    assert!(
        resumed
            .updates
            .iter()
            .any(|u| u["params"]["update"]["sessionUpdate"] == "replay_complete")
    );

    let cancel_id = resumed
        .send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "Slow work" }]
            }),
        )
        .await;
    resumed.wait_for_id(cancel_id, &mut |_, _| json!({})).await;
    resumed
        .send_notification("session/cancel", json!({ "sessionId": session_id }))
        .await;
    resumed
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "state_update"
                    && u["params"]["update"]["state"] == "idle"
                    && u["params"]["update"]["stopReason"] == "cancelled"
            },
            |_, _| json!({}),
        )
        .await;
    let _ = resumed.child.kill().await;
}

fn handle_v2_batch_form(method: &str, params: &Value, form_count: &AtomicUsize) -> Value {
    if method != "elicitation/create" {
        return json!({});
    }
    form_count.fetch_add(1, Ordering::Relaxed);
    assert_eq!(params["message"], "Answer these questions.");
    let schema = &params["requestedSchema"];
    let properties = schema["properties"].as_object().unwrap();
    assert_eq!(properties["question_1"]["type"], "string");
    assert_eq!(properties["question_1"]["title"], "Name the release?");
    assert_eq!(properties["question_1"]["minLength"], 1);
    assert_eq!(properties["question_2"]["type"], "array");
    assert_eq!(properties["question_2"]["minItems"], 1);
    assert!(
        properties["question_2"]["items"]["anyOf"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |option| option["const"] == "lint" && option["description"] == "Run static checks."
            ),
        "multi-select titled options: {:?}",
        properties["question_2"]
    );
    assert_eq!(properties["question_2_other"]["type"], "string");
    assert_eq!(properties["question_3"]["type"], "string");
    assert!(
        properties["question_3"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .any(|option| option["const"] == "staging"),
        "single-select titled options: {:?}",
        properties["question_3"]
    );
    assert!(properties.get("question_3_other").is_none());
    assert_eq!(properties["question_3_note"]["type"], "string");
    json!({
        "action": "accept",
        "content": {
            "question_1": "v1 rollout",
            "question_2": ["lint"],
            "question_2_other": "manual audit",
            "question_3_note": "decide later"
        }
    })
}

#[tokio::test]
async fn acp_v2_delivers_question_batch_in_one_form() {
    let fixture = AcpFixture::new("v2-form-batch");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "ask-v2-batch".to_owned(),
                name: "ask".to_owned(),
                args: json!({
                    "questions": [
                        { "question": "Name the release?" },
                        {
                            "question": "Which validations?",
                            "options": [
                                { "label": "lint", "description": "Run static checks." },
                                { "label": "tests", "description": "Run executable checks." }
                            ],
                            "allow_multiple": true,
                            "allow_freeform": true
                        },
                        {
                            "question": "Rollout target?",
                            "options": [
                                { "label": "staging", "description": "Deploy only to staging." },
                                { "label": "production", "description": "Deploy to production." }
                            ],
                            "allow_freeform": false
                        }
                    ]
                }),
            },
            MockTurnReply::Text {
                text: "Batch answers received.".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    client
        .call(
            "initialize",
            json!({
                "protocolVersion": 2,
                "info": { "name": "test-client", "version": "1.0" },
                "capabilities": {
                    "elicitation": { "form": {} }
                }
            }),
            |_, _| json!({}),
        )
        .await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();

    let form_count = Arc::new(AtomicUsize::new(0));
    let prompt_forms = Arc::clone(&form_count);
    let prompt_resp = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "Ask the batch" }]
            }),
            move |method, params| handle_v2_batch_form(method, params, &prompt_forms),
        )
        .await;
    assert!(prompt_resp["result"]["messageId"].as_str().is_some());
    let update_forms = Arc::clone(&form_count);
    client
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "state_update"
                    && u["params"]["update"]["state"] == "idle"
                    && u["params"]["update"]["stopReason"] == "end_turn"
            },
            move |method, params| handle_v2_batch_form(method, params, &update_forms),
        )
        .await;
    assert_eq!(
        form_count.load(Ordering::Relaxed),
        1,
        "batch must use one native form"
    );
    assert!(
        client.updates.iter().any(|u| {
            u["params"]["update"]["sessionUpdate"] == "state_update"
                && u["params"]["update"]["state"] == "requires_action"
        }),
        "v2 form exposes requires_action state: {:?}",
        client.updates
    );
    assert!(
        client.updates.iter().any(|u| {
            u["params"]["update"]["sessionUpdate"] == "state_update"
                && u["params"]["update"]["state"] == "running"
        }),
        "v2 form resumes running state: {:?}",
        client.updates
    );

    let bodies: Vec<Value> = server
        .recorded_requests()
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    let answer_output = bodies
        .iter()
        .flat_map(|body| body["messages"].as_array().cloned().unwrap_or_default())
        .find_map(|message| {
            (message["role"] == "tool" && message["tool_call_id"] == "ask-v2-batch")
                .then(|| message["content"].as_str().unwrap_or_default().to_owned())
        })
        .unwrap_or_else(|| panic!("missing v2 ask output in provider requests: {bodies:?}"));
    assert!(answer_output.contains("Q: Name the release?\nA: v1 rollout"));
    assert!(answer_output.contains("Q: Which validations?\nA:\n- lint\n- manual audit"));
    assert!(answer_output.contains("Q: Rollout target?\nA: (unanswered)\nNote: decide later"));

    let _ = client.child.kill().await;
}

async fn wait_v2_turn_end(client: &mut AcpClient) {
    client
        .wait_for_update(
            |update| {
                update["params"]["update"]["sessionUpdate"] == "state_update"
                    && update["params"]["update"]["state"] == "idle"
                    && update["params"]["update"]["stopReason"] == "end_turn"
            },
            |_, _| json!({}),
        )
        .await;
}

fn find_config_option<'a>(options: &'a [Value], config_id: &str) -> Option<&'a Value> {
    options
        .iter()
        .find(|option| option["configId"] == config_id || option["id"] == config_id)
}

fn select_values(option: &Value) -> Vec<String> {
    let mut values = Vec::new();
    for entry in option["options"].as_array().cloned().unwrap_or_default() {
        if let Some(value) = entry["value"].as_str() {
            values.push(value.to_owned());
        }
        for nested in entry["options"].as_array().cloned().unwrap_or_default() {
            if let Some(value) = nested["value"].as_str() {
                values.push(value.to_owned());
            }
        }
    }
    values
}

fn config_options_json(response: &Value) -> Vec<Value> {
    response["result"]["configOptions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn update_config_options_json(update: &Value) -> Vec<Value> {
    update["params"]["update"]["configOptions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

async fn initialize_v2(client: &mut AcpClient) -> Value {
    client
        .call(
            "initialize",
            json!({
                "protocolVersion": 2,
                "info": { "name": "test-client", "version": "1.0" },
                "capabilities": {},
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await
}

#[tokio::test]
async fn acp_parallel_startup_creates_distinct_sessions_without_internal_errors() {
    let fixture = AcpFixture::new("parallel-startup");
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut warm = AcpClient::spawn(&fixture).await;
    initialize_v2(&mut warm).await;
    let warm_created = warm
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        warm_created.get("error").is_none(),
        "warm session starts: {warm_created:?}"
    );
    let _ = warm.child.kill().await;
    let _ = warm.child.wait().await;

    let mut clients = join_all((0..8).map(|_| {
        let fixture = &fixture;
        async move { AcpClient::spawn(fixture).await }
    }))
    .await;
    let initialized = join_all(
        clients
            .iter_mut()
            .map(|client| async move { initialize_v2(client).await }),
    )
    .await;
    for response in &initialized {
        assert!(
            response.get("error").is_none(),
            "parallel initialize succeeds: {response:?}"
        );
    }
    let created = join_all(clients.iter_mut().map(|client| {
        let root = fixture.root.clone();
        async move {
            client
                .call(
                    "session/new",
                    json!({ "cwd": root, "mcpServers": [] }),
                    |_, _| json!({}),
                )
                .await
        }
    }))
    .await;
    let mut ids = std::collections::BTreeSet::new();
    for response in &created {
        assert!(
            response.get("error").is_none(),
            "parallel session/new succeeds without -32603: {response:?}"
        );
        let id = response["result"]["sessionId"]
            .as_str()
            .unwrap_or_else(|| panic!("session id in {response:?}"))
            .to_owned();
        assert!(ids.insert(id.clone()), "duplicate session id {id}");
        assert!(
            fixture
                .root
                .join(format!(".agents/sessions/{id}.db"))
                .is_file(),
            "session database exists for {id}"
        );
    }
    assert_eq!(ids.len(), 8, "created responses: {created:?}");
    for client in &mut clients {
        let _ = client.child.kill().await;
        let _ = client.child.wait().await;
    }
}

#[tokio::test]
async fn acp_without_provider_credentials_omits_default_model_choice() {
    let fixture = AcpFixture::new("unconfigured-credentials");
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_lh"))
        .arg("acp")
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .env("OPENROUTER_API_KEY", "   ")
        .env("OPENAI_API_KEY", "\t")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("GEMINI_API_KEY")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut client = AcpClient {
        child,
        stdin,
        lines: BufReader::new(stdout).lines(),
        next_id: 0,
        updates: Vec::new(),
    };
    initialize_v2(&mut client).await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        created.get("error").is_none(),
        "unconfigured session starts: {created:?}"
    );
    let options = config_options_json(&created);
    let model = find_config_option(&options, "model");
    assert!(
        model.is_none(),
        "model configOption is omitted without provider credentials: {options:?}"
    );
    assert!(
        !options
            .iter()
            .flat_map(select_values)
            .any(|value| value == "default"),
        "no synthetic default model choice is advertised: {options:?}"
    );
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_advertised_models_round_trip_and_current_model_set_is_idempotent() {
    let fixture = AcpFixture::new("model-round-trip");
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut v2 = AcpClient::spawn(&fixture).await;
    initialize_v2(&mut v2).await;
    let created = v2
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let options = config_options_json(&created);
    let model = find_config_option(&options, "model").unwrap();
    let mut values = select_values(model);
    values.sort();
    values.dedup();
    assert!(
        values.contains(&"mock/m1".to_owned()) && values.contains(&"mock/m2".to_owned()),
        "mock models are advertised: {values:?}"
    );
    assert!(
        !values.iter().any(|value| value == "default"),
        "no synthetic default model choice is advertised: {values:?}"
    );
    for value in &values {
        let response = v2
            .call(
                "session/set_config_option",
                json!({
                    "sessionId": session_id,
                    "configId": "model",
                    "type": "id",
                    "value": value
                }),
                |_, _| json!({}),
            )
            .await;
        assert!(
            response.get("error").is_none(),
            "v2 accepts advertised model {value}: {response:?}"
        );
    }
    let current = values.last().unwrap().clone();
    let idempotent_v2 = v2
        .call(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": "model",
                "type": "id",
                "value": current
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        idempotent_v2.get("error").is_none(),
        "v2 current-model set is a clean no-op: {idempotent_v2:?}"
    );
    let _ = v2.child.kill().await;
    let _ = v2.child.wait().await;

    let mut v1 = AcpClient::spawn(&fixture).await;
    v1.call(
        "initialize",
        json!({
            "protocolVersion": 1,
            "clientCapabilities": {
                "auth": { "terminal": true },
                "elicitation": { "form": {} },
                "session": { "notices": {}, "compaction": {} }
            }
        }),
        |_, _| json!({}),
    )
    .await;
    let created = v1
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    for value in &values {
        let response = v1
            .call(
                "session/set_model",
                json!({
                    "sessionId": session_id,
                    "modelId": value
                }),
                |_, _| json!({}),
            )
            .await;
        assert!(
            response.get("error").is_none(),
            "v1 accepts advertised model {value}: {response:?}"
        );
    }
    let current = values.last().unwrap().clone();
    let idempotent_v1 = v1
        .call(
            "session/set_model",
            json!({
                "sessionId": session_id,
                "modelId": current
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        idempotent_v1.get("error").is_none(),
        "v1 current-model set is a clean no-op: {idempotent_v1:?}"
    );
    let _ = v1.child.kill().await;
}

#[tokio::test]
async fn acp_model_selection_survives_close_resume_and_load() {
    let fixture = AcpFixture::new("model-persistence");
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    initialize_v2(&mut client).await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let switched = client
        .call(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": "model",
                "type": "id",
                "value": "mock/m2"
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        switched.get("error").is_none(),
        "initial model switch succeeds: {switched:?}"
    );
    client
        .call(
            "session/close",
            json!({ "sessionId": session_id }),
            |_, _| json!({}),
        )
        .await;
    let _ = client.child.kill().await;
    let _ = client.child.wait().await;

    let mut resumed = AcpClient::spawn(&fixture).await;
    initialize_v2(&mut resumed).await;
    let resumed_response = resumed
        .call(
            "session/resume",
            json!({ "sessionId": session_id, "cwd": fixture.root }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        resumed_response.get("error").is_none(),
        "v2 resume succeeds: {resumed_response:?}"
    );
    let options = config_options_json(&resumed_response);
    let model = find_config_option(&options, "model").unwrap();
    assert_eq!(model["currentValue"], "mock/m2");
    resumed
        .call(
            "session/close",
            json!({ "sessionId": session_id }),
            |_, _| json!({}),
        )
        .await;
    let _ = resumed.child.kill().await;
    let _ = resumed.child.wait().await;

    let mut loaded = AcpClient::spawn(&fixture).await;
    loaded
        .call(
            "initialize",
            json!({ "protocolVersion": 1, "clientCapabilities": {} }),
            |_, _| json!({}),
        )
        .await;
    let loaded_response = loaded
        .call(
            "session/load",
            json!({ "sessionId": session_id, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        loaded_response.get("error").is_none(),
        "v1 load succeeds: {loaded_response:?}"
    );
    let options = config_options_json(&loaded_response);
    let model = find_config_option(&options, "model").unwrap();
    assert_eq!(model["currentValue"], "mock/m2");
    let _ = loaded.child.kill().await;
}

#[tokio::test]
async fn acp_invalid_default_model_returns_invalid_params_with_detail() {
    let fixture = AcpFixture::new("invalid-default-model");
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    initialize_v2(&mut client).await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let response = client
        .call(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": "model",
                "type": "id",
                "value": "default"
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(response["error"]["code"], -32602, "response: {response:?}");
    let detail = response["error"]["data"].as_str().unwrap_or("");
    assert!(
        detail.contains("invalid model") && detail.contains("default"),
        "invalid model error has actionable detail: {response:?}"
    );
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_v2_advertises_cached_catalog_models() {
    let fixture = AcpFixture::new("cached-catalog");
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    {
        let user = lh_core::bootstrap::open_user_database(&fixture.home);
        let catalog = lh_core::bootstrap::open_catalog_store(&user);
        catalog
            .write(
                "mock",
                &[lh_core::ModelEntry {
                    id: "cached-deep".to_owned(),
                    display_name: Some("Cached Deep".to_owned()),
                    context_window: Some(128000),
                    output_limit: Some(8192),
                    thinking_levels: vec!["low".to_owned(), "high".to_owned()],
                    thinking_style: Some(lh_core::ThinkingStyle::Effort),
                    input_image: Some(false),
                    format: None,
                }],
                "mock-cache",
                lh_core::TimestampMs(1),
            )
            .await
            .unwrap();
    }
    fixture.configure_model("mock/cached-deep").await;

    let mut client = AcpClient::spawn(&fixture).await;
    client
        .call(
            "initialize",
            json!({
                "protocolVersion": 2,
                "info": { "name": "test-client", "version": "1.0" },
                "capabilities": {},
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let options = config_options_json(&created);
    let model = find_config_option(&options, "model")
        .unwrap_or_else(|| panic!("missing model option in {created:?}"));
    assert_eq!(model["currentValue"], "mock/cached-deep");
    let values = select_values(model);
    assert!(values.contains(&"mock/m1".to_owned()));
    assert!(values.contains(&"mock/m2".to_owned()));
    assert_eq!(
        values
            .iter()
            .filter(|value| value.as_str() == "mock/cached-deep")
            .count(),
        1,
        "cached catalog model appears once: {values:?}"
    );
    let thought = find_config_option(&options, "thought_level").unwrap();
    assert_eq!(select_values(thought), vec!["off", "low", "high"]);

    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_v1_unconfigured_model_config_and_legacy_set_model_reach_provider() {
    let fixture = AcpFixture::new("unconfigured-v1");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "first".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "second".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());

    let mut client = AcpClient::spawn(&fixture).await;
    client
        .call(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {
                    "auth": { "terminal": true },
                    "elicitation": { "form": {} },
                    "session": { "notices": {}, "compaction": {} }
                }
            }),
            |_, _| json!({}),
        )
        .await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();

    let configured = client
        .call(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": "model",
                "value": "mock/m1"
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        configured.get("error").is_none(),
        "model config succeeds from UnconfiguredProvider: {configured:?}"
    );
    let first_prompt = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "first turn" }]
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(first_prompt["result"]["stopReason"], "end_turn");
    assert_eq!(server.recorded_requests().len(), 1);

    let legacy = client
        .call(
            "session/set_model",
            json!({
                "sessionId": session_id,
                "modelId": "mock/m2"
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        legacy.get("error").is_none(),
        "legacy session/set_model succeeds: {legacy:?}"
    );
    let second_prompt = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "second turn" }]
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(second_prompt["result"]["stopReason"], "end_turn");
    assert_eq!(server.recorded_requests().len(), 2);

    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_v2_cross_provider_model_switch_routes_next_turn() {
    let fixture = AcpFixture::new("cross-provider");
    let server_a = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "provider a".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    let server_b = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "provider b".to_owned(),
            delay_ms: 0,
        }],
        "ALLOW",
    );
    let models = "[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\nthinking_levels = [\"low\", \"medium\", \"high\"]\n";
    fixture.install_provider("mockprov-a", "mocka", &server_a.base_url(), models, None);
    fixture.install_provider("mockprov-b", "mockb", &server_b.base_url(), models, None);
    fixture.configure_model("mocka/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    client
        .call(
            "initialize",
            json!({
                "protocolVersion": 2,
                "info": { "name": "test-client", "version": "1.0" },
                "capabilities": {},
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let options = config_options_json(&created);
    let model = find_config_option(&options, "model").unwrap();
    let groups: Vec<&str> = model["options"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|group| group["groupId"].as_str())
        .collect();
    assert_eq!(groups, vec!["mocka", "mockb"]);

    let first_prompt = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "use provider a" }]
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(first_prompt.get("error").is_none());
    wait_v2_turn_end(&mut client).await;
    assert_eq!(server_a.recorded_requests().len(), 1);
    assert_eq!(server_b.recorded_requests().len(), 0);

    let switched = client
        .call(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": "model",
                "type": "id",
                "value": "mockb/m1"
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        switched.get("error").is_none(),
        "cross-provider switch succeeds: {switched:?}"
    );
    let options = config_options_json(&switched);
    let model = find_config_option(&options, "model").unwrap();
    assert_eq!(model["currentValue"], "mockb/m1");

    let second_prompt = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "use provider b" }]
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(second_prompt.get("error").is_none());
    wait_v2_turn_end(&mut client).await;
    assert_eq!(server_a.recorded_requests().len(), 1);
    assert_eq!(server_b.recorded_requests().len(), 1);

    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_v2_model_switch_dynamically_updates_thought_levels() {
    let fixture = AcpFixture::new("dynamic-thought");
    let server = MockLlmServer::start(Vec::new(), "ALLOW");
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    client
        .call(
            "initialize",
            json!({
                "protocolVersion": 2,
                "info": { "name": "test-client", "version": "1.0" },
                "capabilities": {},
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let options = config_options_json(&created);
    let thought = find_config_option(&options, "thought_level").unwrap();
    assert_eq!(select_values(thought), vec!["off", "low", "medium", "high"]);

    let non_reasoning = client
        .call(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": "model",
                "type": "id",
                "value": "mock/m2"
            }),
            |_, _| json!({}),
        )
        .await;
    let update = client
        .wait_for_update(
            |update| update["params"]["update"]["sessionUpdate"] == "config_option_update",
            |_, _| json!({}),
        )
        .await;
    let update_options = update_config_options_json(&update);
    assert!(
        find_config_option(&update_options, "thought_level").is_none(),
        "non-reasoning update omits thought_level: {update_options:?}"
    );
    let options = config_options_json(&non_reasoning);
    assert!(
        find_config_option(&options, "thought_level").is_none(),
        "non-reasoning model omits thought_level: {options:?}"
    );

    let reasoning = client
        .call(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": "model",
                "type": "id",
                "value": "mock/m1"
            }),
            |_, _| json!({}),
        )
        .await;
    let update = client
        .wait_for_update(
            |update| update["params"]["update"]["sessionUpdate"] == "config_option_update",
            |_, _| json!({}),
        )
        .await;
    let update_options = update_config_options_json(&update);
    let thought = find_config_option(&update_options, "thought_level").unwrap();
    assert_eq!(select_values(thought), vec!["off", "low", "medium", "high"]);
    let options = config_options_json(&reasoning);
    let thought = find_config_option(&options, "thought_level").unwrap();
    assert_eq!(select_values(thought), vec!["off", "low", "medium", "high"]);

    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_v2_stale_catalog_refresh_pushes_updated_model_options() {
    let fixture = AcpFixture::new("catalog-refresh");
    let catalog_body = json!({
        "data": [{
            "id": "live-reasoner",
            "name": "Live Reasoner",
            "supported_parameters": ["reasoning"],
            "context_length": 128000
        }]
    });
    let server = MockLlmServer::start_with_catalog(Vec::new(), "ALLOW", Some(catalog_body));
    fixture.install_provider(
        "mockcat",
        "mock",
        &server.base_url(),
        "[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n",
        Some("/catalog"),
    );
    fixture.configure_model("mock/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    client
        .call(
            "initialize",
            json!({
                "protocolVersion": 2,
                "info": { "name": "test-client", "version": "1.0" },
                "capabilities": {},
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let update = client
        .wait_for_update(
            |update| {
                update["params"]["update"]["sessionUpdate"] == "config_option_update"
                    && update_config_options_json(update)
                        .iter()
                        .find(|option| option["configId"] == "model")
                        .is_some_and(|model| {
                            select_values(model).contains(&"mock/live-reasoner".to_owned())
                        })
            },
            |_, _| json!({}),
        )
        .await;
    let options = update_config_options_json(&update);
    let model = find_config_option(&options, "model").unwrap();
    assert!(select_values(model).contains(&"mock/live-reasoner".to_owned()));

    let switched = client
        .call(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": "model",
                "type": "id",
                "value": "mock/live-reasoner"
            }),
            |_, _| json!({}),
        )
        .await;
    let options = config_options_json(&switched);
    let thought = find_config_option(&options, "thought_level").unwrap();
    assert_eq!(select_values(thought), vec!["off", "low", "medium", "high"]);

    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_v1_mid_turn_steer_reaches_next_model_step_without_cancel() {
    let fixture = AcpFixture::new("steer-v1");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "first".to_owned(),
                delay_ms: 1200,
            },
            MockTurnReply::Text {
                text: "steered".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    let init = client
        .call(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(
        init["result"]["agentCapabilities"]["_meta"]["acpc/midTurnInput"],
        true
    );
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let prompt_id = client
        .send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "start slowly" }]
            }),
        )
        .await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    let steered = client
        .call(
            "session/steer",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "mid-turn correction" }]
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(steered["result"]["accepted"], true);
    assert_eq!(steered["result"]["mode"], "steered");
    let finished = client.wait_for_id(prompt_id, &mut |_, _| json!({})).await;
    assert_eq!(finished["result"]["stopReason"], "end_turn");
    let requests = server.recorded_requests();
    assert_eq!(requests.len(), 2, "provider requests: {requests:?}");
    assert!(requests[0].contains("start slowly"));
    assert!(requests[1].contains("mid-turn correction"));
}

#[tokio::test]
async fn acp_v1_mid_turn_steer_after_completion_is_idle_not_queued() {
    let fixture = AcpFixture::new("steer-idle-v1");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "first".to_owned(),
                delay_ms: 0,
            },
            MockTurnReply::Text {
                text: "next".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    client
        .call(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await;
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let first = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "start" }]
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(first["result"]["stopReason"], "end_turn");
    let late = client
        .call(
            "session/steer",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "late correction" }]
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(late["result"]["accepted"], false);
    assert_eq!(late["result"]["mode"], "idle");
    let next = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "next normal" }]
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(next["result"]["stopReason"], "end_turn");
    let requests = server.recorded_requests();
    assert_eq!(requests.len(), 2, "provider requests: {requests:?}");
    assert!(requests[1].contains("next normal"));
    assert!(
        !requests[1].contains("late correction"),
        "idle steer leaked into the next provider request: {}",
        requests[1]
    );
}

#[tokio::test]
async fn acp_v2_mid_turn_steer_reaches_next_model_step_without_cancel() {
    let fixture = AcpFixture::new("steer-v2");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "first".to_owned(),
                delay_ms: 1200,
            },
            MockTurnReply::Text {
                text: "steered".to_owned(),
                delay_ms: 0,
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider(&server.base_url());
    fixture.configure_model("mock/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    let init = client
        .call(
            "initialize",
            json!({
                "protocolVersion": 2,
                "info": { "name": "test-client", "version": "1.0" },
                "capabilities": {},
                "clientCapabilities": {}
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(
        init["result"]["capabilities"]["_meta"]["acpc/midTurnInput"],
        true
    );
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let prompt_id = client
        .send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "start slowly" }]
            }),
        )
        .await;
    client.wait_for_id(prompt_id, &mut |_, _| json!({})).await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    let steered = client
        .call(
            "session/steer",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "mid-turn correction" }]
            }),
            |_, _| json!({}),
        )
        .await;
    assert_eq!(steered["result"]["accepted"], true);
    assert_eq!(steered["result"]["mode"], "steered");
    client
        .wait_for_update(
            |u| {
                u["params"]["update"]["sessionUpdate"] == "state_update"
                    && u["params"]["update"]["state"] == "idle"
                    && u["params"]["update"]["stopReason"] == "end_turn"
            },
            |_, _| json!({}),
        )
        .await;
    let requests = server.recorded_requests();
    assert_eq!(requests.len(), 2, "provider requests: {requests:?}");
    assert!(requests[0].contains("start slowly"));
    assert!(requests[1].contains("mid-turn correction"));
}
