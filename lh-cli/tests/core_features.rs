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

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
enum MockTurnReply {
    Hold,
    Text {
        text: String,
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
    paths: Arc<Mutex<Vec<String>>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockLlmServer {
    fn start(turns: Vec<MockTurnReply>, review_reply: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock llm");
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let shutdown = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let paths = Arc::new(Mutex::new(Vec::new()));
        let queue = Arc::new(Mutex::new(VecDeque::from(turns)));
        let review_text = Arc::new(review_reply.to_owned());
        let flag = Arc::clone(&shutdown);
        let captured = Arc::clone(&requests);
        let captured_paths = Arc::clone(&paths);
        let handle = thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        let queue = Arc::clone(&queue);
                        let review_text = Arc::clone(&review_text);
                        let captured = Arc::clone(&captured);
                        let captured_paths = Arc::clone(&captured_paths);
                        let worker_flag = Arc::clone(&flag);
                        thread::spawn(move || {
                            serve_http(
                                stream,
                                &queue,
                                &review_text,
                                &captured,
                                &captured_paths,
                                worker_flag,
                            )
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
            paths,
            handle: Some(handle),
        }
    }

    fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn captured_requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    fn captured_paths(&self) -> Vec<String> {
        self.paths.lock().unwrap().clone()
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
    captured: &Mutex<Vec<String>>,
    captured_paths: &Mutex<Vec<String>>,
    shutdown: Arc<AtomicBool>,
) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut content_length = 0usize;
    let mut header_end = None;
    let mut request_target = String::new();
    let mut request_method = String::new();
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
                    let request_line = headers.lines().next().unwrap_or("");
                    let mut request_parts = request_line.split_whitespace();
                    request_method = request_parts.next().unwrap_or("").to_owned();
                    let target = request_parts.next().unwrap_or("").to_owned();
                    request_target = target.clone();
                    captured_paths.lock().unwrap().push(target);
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
    if request_method == "GET" && request_target.ends_with("/models") {
        let payload = json!({
            "data": [{
                "id": "m4",
                "name": "Mock responses catalog model",
                "context_length": 32768,
                "endpoints": ["/api/v1/chat/completions", "/api/v1/responses"],
                "architecture": { "input_modalities": ["text"] }
            }]
        })
        .to_string();
        write_http(&mut stream, "application/json", &payload);
        return;
    }
    let body_str = body.to_string();
    if body_str.contains("command approval reviewer") {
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

    captured.lock().unwrap().push(body_str);
    let reply = queue
        .lock()
        .unwrap()
        .pop_front()
        .unwrap_or(MockTurnReply::Text {
            text: "fallback done".to_owned(),
        });
    let is_responses = request_target.ends_with("/responses");
    match reply {
        MockTurnReply::Hold => {
            while !shutdown.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(20));
            }
        }
        MockTurnReply::Text { text } if is_responses => {
            let event1 = json!({
                "type": "response.output_text.delta",
                "delta": text
            });
            let event2 = json!({
                "type": "response.output_item.done",
                "item": {
                    "type": "message",
                    "content": [{ "type": "output_text", "text": text }]
                }
            });
            let event3 = json!({
                "type": "response.completed",
                "response": {
                    "usage": { "input_tokens": 12, "output_tokens": 5 }
                }
            });
            let sse = format!(
                "data: {event1}

data: {event2}

data: {event3}

"
            );
            write_http(&mut stream, "text/event-stream", &sse);
        }
        MockTurnReply::Text { text } => {
            let event1 = json!({
                "choices": [{ "delta": { "content": text }, "finish_reason": Value::Null }]
            });
            let event2 = json!({
                "choices": [{ "delta": {}, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 12, "completion_tokens": 5 }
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

struct CoreFixture {
    base: PathBuf,
    root: PathBuf,
    home: PathBuf,
}

impl CoreFixture {
    fn new(tag: &str) -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let serial = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!(
            "lh-core-e2e-{tag}-{}-{time}-{serial}",
            std::process::id()
        ));
        let root = base.join("project");
        let home = base.join("home");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&home).unwrap();
        fs::write(root.join("AGENTS.md"), "# test project\n").unwrap();
        Self { base, root, home }
    }

    fn install_mock_provider_with_tool(&self, base_url: &str, lua_body: &str) {
        let ext_src = self.base.join("mock-core-ext");
        fs::create_dir_all(&ext_src).unwrap();
        fs::write(
            ext_src.join("extension.toml"),
            format!(
                "name = \"mockcore\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = [\"tool\"]\n\n[provider]\nid = \"mock\"\nbase_url = \"{base_url}\"\nformat = \"chat-completions\"\n[provider.auth]\nkind = \"none\"\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n"
            ),
        )
        .unwrap();
        fs::write(ext_src.join("main.lua"), lua_body).unwrap();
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

    fn install_mock_provider_with_catalog_detection(&self, base_url: &str) {
        let ext_src = self.base.join("mock-catalog-ext");
        fs::create_dir_all(&ext_src).unwrap();
        fs::write(
            ext_src.join("extension.toml"),
            format!(
                "name = \"mockcatalog\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"{base_url}\"\nformat = \"chat-completions\"\ncatalog_url = \"{base_url}/models\"\ncatalog_reader = \"openai-list\"\n[provider.auth]\nkind = \"none\"\n"
            ),
        )
        .unwrap();
        fs::write(ext_src.join("main.lua"), "return {}\n").unwrap();
        let install_out = Command::new(env!("CARGO_BIN_EXE_lh"))
            .args(["install", ext_src.to_str().unwrap()])
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .output()
            .unwrap();
        assert!(
            install_out.status.success(),
            "install catalog detection extension failed: {}",
            String::from_utf8_lossy(&install_out.stderr)
        );
    }

    fn install_mock_provider_with_format_override(&self, base_url: &str) {
        let ext_src = self.base.join("mock-format-ext");
        fs::create_dir_all(&ext_src).unwrap();
        fs::write(
            ext_src.join("extension.toml"),
            format!(
                "name = \"mockformat\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"{base_url}\"\nformat = \"chat-completions\"\n[provider.auth]\nkind = \"none\"\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n[[provider.models]]\nid = \"m2\"\ncontext_window = 32768\ninput_image = false\nformat = \"responses\"\n[[provider.format_rules]]\npattern = \"m3*\"\nformat = \"responses\"\n[[provider.models]]\nid = \"m3\"\ncontext_window = 32768\ninput_image = false\n"
            ),
        )
        .unwrap();
        fs::write(ext_src.join("main.lua"), "return {}\n").unwrap();
        let install_out = Command::new(env!("CARGO_BIN_EXE_lh"))
            .args(["install", ext_src.to_str().unwrap()])
            .current_dir(&self.root)
            .env("HOME", &self.home)
            .output()
            .unwrap();
        assert!(
            install_out.status.success(),
            "install format override extension failed: {}",
            String::from_utf8_lossy(&install_out.stderr)
        );
    }

    async fn configure_model_async(&self, model: &str) {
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
        writer
            .set(
                "subagents.default_model",
                model,
                lh_core::WriteScope::Project,
                lh_core::TimestampMs(2),
            )
            .await
            .unwrap();
        writer
            .set(
                "dynamic_workflows.default_model",
                model,
                lh_core::WriteScope::Project,
                lh_core::TimestampMs(3),
            )
            .await
            .unwrap();
    }

    async fn configure_key_async(&self, key: &str, value: &str) {
        lh_core::ensure_state_tree(&self.root).unwrap();
        let project = lh_core::bootstrap::open_project_database(&self.root);
        let user = lh_core::bootstrap::open_user_database(&self.home);
        let mut writer = lh_core::bootstrap::open_configuration_writer(project, user, Vec::new())
            .await
            .unwrap();
        writer
            .set(
                key,
                value,
                lh_core::WriteScope::Project,
                lh_core::TimestampMs(10),
            )
            .await
            .unwrap();
    }

    fn configure_model(&self, model: &str) {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(self.configure_model_async(model));
    }
}

impl Drop for CoreFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

struct AcpClient {
    child: tokio::process::Child,
    stdin: tokio::process::ChildStdin,
    lines: tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    next_id: u64,
    notifications: Vec<Value>,
}

impl AcpClient {
    async fn spawn(fixture: &CoreFixture) -> Self {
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
            notifications: Vec::new(),
        }
    }

    async fn send_raw(&mut self, msg: &Value) {
        let line = serde_json::to_string(msg).unwrap();
        self.stdin.write_all(line.as_bytes()).await.unwrap();
        self.stdin.write_all(b"\n").await.unwrap();
        self.stdin.flush().await.unwrap();
    }

    async fn call<F>(&mut self, method: &str, params: Value, mut on_server_req: F) -> Value
    where
        F: FnMut(&str, &Value) -> Value,
    {
        self.next_id += 1;
        let id = self.next_id;
        self.send_raw(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))
        .await;
        loop {
            let line = tokio::time::timeout(Duration::from_secs(15), self.lines.next_line())
                .await
                .expect("timed out waiting for ACP output")
                .unwrap()
                .expect("unexpected EOF on ACP stdout");
            let msg: Value = serde_json::from_str(&line).unwrap();
            if msg.get("id").and_then(Value::as_u64) == Some(id) && msg.get("method").is_none() {
                return msg;
            }
            if let Some(req_method) = msg.get("method").and_then(Value::as_str)
                && let Some(req_id) = msg.get("id")
            {
                let result = on_server_req(req_method, &msg["params"]);
                self.send_raw(&json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": result,
                }))
                .await;
            } else if msg.get("method").is_some() {
                self.notifications.push(msg);
            }
        }
    }

    async fn begin_call(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.send_raw(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))
        .await;
        id
    }

    async fn notify(&mut self, method: &str, params: Value) {
        self.send_raw(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }))
        .await;
    }

    async fn wait_response<F>(&mut self, id: u64, window: Duration, mut on_server_req: F) -> Value
    where
        F: FnMut(&str, &Value) -> Value,
    {
        let deadline = tokio::time::Instant::now() + window;
        loop {
            let remaining = deadline
                .checked_duration_since(tokio::time::Instant::now())
                .expect("timed out waiting for ACP response");
            let line = tokio::time::timeout(remaining, self.lines.next_line())
                .await
                .expect("timed out waiting for ACP output")
                .unwrap()
                .expect("unexpected EOF on ACP stdout");
            let msg: Value = serde_json::from_str(&line).unwrap();
            if msg.get("id").and_then(Value::as_u64) == Some(id) && msg.get("method").is_none() {
                return msg;
            }
            if let Some(req_method) = msg.get("method").and_then(Value::as_str)
                && let Some(req_id) = msg.get("id")
            {
                let result = on_server_req(req_method, &msg["params"]);
                self.send_raw(&json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": result,
                }))
                .await;
            } else if msg.get("method").is_some() {
                self.notifications.push(msg);
            }
        }
    }

    async fn collect_notifications(&mut self, window: Duration) {
        let deadline = tokio::time::Instant::now() + window;
        while let Some(remaining) = deadline.checked_duration_since(tokio::time::Instant::now()) {
            let line = match tokio::time::timeout(remaining, self.lines.next_line()).await {
                Ok(Ok(Some(line))) => line,
                Ok(Ok(None)) | Err(_) => break,
                Ok(Err(_)) => break,
            };
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if msg.get("method").is_some() && msg.get("id").is_some() {
                self.send_raw(&json!({
                    "jsonrpc": "2.0",
                    "id": msg["id"].clone(),
                    "result": {},
                }))
                .await;
            } else if msg.get("method").is_some() {
                self.notifications.push(msg);
            }
        }
    }
}

fn captured_json_requests(server: &MockLlmServer) -> Vec<Value> {
    server
        .captured_requests()
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect()
}

fn request_system_text(request: &Value) -> String {
    request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["role"] == "system")
        .filter_map(|message| message["content"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn request_tool_names(request: &Value) -> Vec<String> {
    request["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool.pointer("/function/name").and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}

fn subagent_tool(request: &Value) -> Option<&Value> {
    request["tools"]
        .as_array()?
        .iter()
        .find(|tool| tool.pointer("/function/name").and_then(Value::as_str) == Some("subagent"))
}

fn subagent_agent_enum(request: &Value) -> Vec<String> {
    subagent_tool(request)
        .and_then(|tool| tool.pointer("/function/parameters/properties/agent/enum"))
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn assert_parent_system_contract(request: &Value) {
    let system = request_system_text(request);
    for forbidden in [
        "Available native lh subagents",
        "agent catalog",
        "model:",
        "/config",
        "enabled by default",
        "accessed via an API",
        "think step-by-step",
        "System reminders",
    ] {
        assert!(
            !system.contains(forbidden),
            "parent system must not contain {forbidden:?}: {system}"
        );
    }
}

async fn wait_for_mock_requests(server: &MockLlmServer, count: usize) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if server.captured_requests().len() >= count {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {count} mock provider requests: {:?}",
            server.captured_requests()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn query_strings(db_path: &std::path::Path, sql: &str) -> Vec<String> {
    let raw = turso::Builder::new_local(db_path.to_str().unwrap())
        .build()
        .await
        .unwrap()
        .connect()
        .unwrap();
    let mut rows = raw.query(sql, ()).await.unwrap();
    let mut values = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        values.push(row.get::<String>(0).unwrap());
    }
    values
}

async fn wait_for_background_completion(db_path: &std::path::Path) -> Vec<String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    loop {
        let states = query_strings(
            db_path,
            "SELECT state FROM background_task WHERE command LIKE '%cascade-followup%'",
        )
        .await;
        if states.iter().any(|state| state == "completed") {
            return states;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "background bash did not complete after cancellation: {states:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn run_cascade_cancel_fixture(kind: &str, tool_args: Value) {
    let fixture = CoreFixture::new(&format!("cascade-{kind}"));
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: format!("{kind}-call"),
                name: kind.to_owned(),
                args: tool_args,
            },
            MockTurnReply::Hold,
            MockTurnReply::ToolCall {
                call_id: format!("{kind}-followup"),
                name: "bash".to_owned(),
                args: json!({
                    "command": "echo cascade-followup",
                    "disposition": "background",
                    "description": "cascade followup"
                }),
            },
            MockTurnReply::Text {
                text: "followup turn completed".to_owned(),
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "");
    fixture.configure_model_async("mock/m1").await;
    lh_core::ensure_state_tree(&fixture.root).unwrap();
    let project = lh_core::bootstrap::open_project_database(&fixture.root);
    let user = lh_core::bootstrap::open_user_database(&fixture.home);
    let mut writer = lh_core::bootstrap::open_configuration_writer(project, user, Vec::new())
        .await
        .unwrap();
    writer
        .set(
            "approval.mode",
            "yolo",
            lh_core::WriteScope::Project,
            lh_core::TimestampMs(4),
        )
        .await
        .unwrap();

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
    assert_eq!(init["result"]["protocolVersion"], 1);
    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();

    let prompt_id = client
        .begin_call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": format!("start {kind} cascade fixture") }]
            }),
        )
        .await;
    wait_for_mock_requests(&server, 2).await;
    let started = tokio::time::Instant::now();
    client
        .notify("session/cancel", json!({ "sessionId": session_id }))
        .await;
    let prompt_resp = client
        .wait_response(prompt_id, Duration::from_secs(5), |method, _| {
            if method == "session/request_permission" {
                return json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } });
            }
            json!({})
        })
        .await;
    let elapsed = started.elapsed();
    assert_eq!(
        prompt_resp["result"]["stopReason"], "cancelled",
        "prompt response after cancel: {prompt_resp}"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "cancelled prompt took {elapsed:?}"
    );

    let session_db_path =
        lh_core::sessions_directory(&fixture.root).join(format!("{session_id}.db"));
    match kind {
        "subagent" => {
            let states = query_strings(&session_db_path, "SELECT state FROM child_run").await;
            assert!(
                !states.is_empty() && states.iter().all(|state| state == "interrupted"),
                "subagent child rows are interrupted without running rows: {states:?}"
            );
        }
        "dynamic_workflow" => {
            let workflow_states =
                query_strings(&session_db_path, "SELECT state FROM workflow_run").await;
            assert!(
                !workflow_states.is_empty()
                    && workflow_states.iter().all(|state| state == "interrupted"),
                "workflow rows are interrupted without running rows: {workflow_states:?}"
            );
            let child_states = query_strings(&session_db_path, "SELECT state FROM child_run").await;
            assert!(
                !child_states.is_empty() && child_states.iter().all(|state| state == "interrupted"),
                "workflow child rows are interrupted without running rows: {child_states:?}"
            );
        }
        "research" => {
            let research_dir = fixture.root.join(".agents/research");
            let databases: Vec<PathBuf> = fs::read_dir(&research_dir)
                .unwrap()
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.extension().is_some_and(|extension| extension == "db"))
                .collect();
            assert_eq!(databases.len(), 1, "research databases: {databases:?}");
            let states = query_strings(&databases[0], "SELECT state FROM research_run").await;
            assert!(
                !states.is_empty() && states.iter().all(|state| state == "interrupted"),
                "research rows are interrupted without running rows: {states:?}"
            );
        }
        _ => unreachable!(),
    }

    let followup_id = client
        .begin_call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "run the followup background command" }]
            }),
        )
        .await;
    let followup_resp = client
        .wait_response(followup_id, Duration::from_secs(15), |method, _| {
            if method == "session/request_permission" {
                return json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } });
            }
            json!({})
        })
        .await;
    assert_eq!(
        followup_resp["result"]["stopReason"], "end_turn",
        "followup response: {followup_resp}"
    );
    let states = wait_for_background_completion(&session_db_path).await;
    assert!(
        states.iter().all(|state| state == "completed"),
        "followup background states: {states:?}"
    );
    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_cascade_cancel_subagent() {
    run_cascade_cancel_fixture(
        "subagent",
        json!({
            "agent": "explore",
            "task": "hold subagent child open",
            "description": "cascade subagent"
        }),
    )
    .await;
}

#[tokio::test]
async fn acp_cascade_cancel_dynamic_workflow() {
    run_cascade_cancel_fixture(
        "dynamic_workflow",
        json!({
            "name": "cascade-flow",
            "script": "local r = agent{agent = 'explore', prompt = 'hold workflow child open', label = 'workflow child'}; return { summary = r }"
        }),
    )
    .await;
}

#[tokio::test]
async fn acp_cascade_cancel_research() {
    run_cascade_cancel_fixture(
        "research",
        json!({
            "action": "run",
            "question": "hold research provider open",
            "depth": "quick",
            "search_tools": [],
            "fetch_tools": []
        }),
    )
    .await;
}

#[test]
fn exec_core_tools_edit_bash_skill_subagent_extension_and_debug_log() {
    let fixture = CoreFixture::new("exec-tools");
    fs::write(fixture.root.join("hello.txt"), "before line\n").unwrap();
    fs::write(
        fixture.root.join("read-note.txt"),
        "read-only content reached the model\n",
    )
    .unwrap();
    let skill_dir = fixture.root.join(".agents/skills/round-five-nested");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: round-five-nested\ndescription: A nested fixture\n---\n\nROUND_FIVE_NESTED_BODY marker.\n",
    )
    .unwrap();
    let nested = fixture.root.join("a/b");
    fs::create_dir_all(&nested).unwrap();

    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "r1".to_owned(),
                name: "read".to_owned(),
                args: json!({ "path": "read-note.txt" }),
            },
            MockTurnReply::ToolCall {
                call_id: "e1".to_owned(),
                name: "edit".to_owned(),
                args: json!({
                    "files": [{
                        "path": "hello.txt",
                        "edits": [{ "old_text": "before line", "new_text": "after line" }]
                    }]
                }),
            },
            MockTurnReply::ToolCall {
                call_id: "b1".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": "echo hello-from-bash" }),
            },
            MockTurnReply::ToolCall {
                call_id: "s1".to_owned(),
                name: "skill".to_owned(),
                args: json!({}),
            },
            MockTurnReply::ToolCall {
                call_id: "skill-load".to_owned(),
                name: "skill".to_owned(),
                args: json!({"name":"round-five-nested"}),
            },
            MockTurnReply::ToolCall {
                call_id: "x1".to_owned(),
                name: "echo_tag".to_owned(),
                args: json!({ "tag": "e2e" }),
            },
            MockTurnReply::ToolCall {
                call_id: "sub1".to_owned(),
                name: "subagent".to_owned(),
                args: json!({
                    "agent": "explore",
                    "task": "Inspect hello.txt",
                    "description": "Inspect file"
                }),
            },
            MockTurnReply::Text {
                text: "Child found after line.".to_owned(),
            },
            MockTurnReply::Text {
                text: "All core exec tools succeeded.".to_owned(),
            },
        ],
        "ALLOW",
    );

    let lua = r#"
register_tool(
    "echo_tag",
    "Echo tag for e2e test",
    {
        type = "object",
        properties = { tag = { type = "string" } },
        required = { "tag" }
    },
    function(args)
        return "lua-tag:" .. tostring(args.tag or "")
    end
)
"#;
    fixture.install_mock_provider_with_tool(&server.base_url(), lua);
    fixture.configure_model("mock/m1");

    let output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "--allow-mutations", "Run core tools"])
        .current_dir(&nested)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();

    assert_eq!(
        output.status.code(),
        Some(0),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(parsed["status"], "completed");
    assert_eq!(parsed["final_text"], "All core exec tools succeeded.");
    assert_eq!(
        fs::read_to_string(fixture.root.join("hello.txt")).unwrap(),
        "after line\n"
    );

    let all_requests = server.captured_requests().join("\n");
    assert!(
        all_requests.contains("read-only content reached the model"),
        "read tool output reaches the next model request: {all_requests}"
    );
    assert!(all_requests.contains("hello-from-bash"));
    assert!(all_requests.contains("extension-authoring"));
    assert!(all_requests.contains("ROUND_FIVE_NESTED_BODY marker."));
    assert!(all_requests.contains("lua-tag:e2e"));
    assert!(all_requests.contains("Child found after line."));

    let requests = captured_json_requests(&server);
    let first = requests.first().unwrap();
    assert_parent_system_contract(first);
    assert_eq!(
        subagent_agent_enum(first),
        vec!["explore".to_owned(), "general".to_owned()]
    );
    let explore_child = requests
        .iter()
        .find(|request| request_system_text(request).contains("You are explore"))
        .unwrap_or_else(|| panic!("missing explore child provider request: {all_requests}"));
    let mut explore_tools = request_tool_names(explore_child);
    explore_tools.sort();
    assert_eq!(explore_tools, vec!["bash".to_owned(), "read".to_owned()]);
    assert!(
        !explore_tools.iter().any(|tool| tool == "echo_tag"),
        "extension tool leaked into explore child: {explore_tools:?}"
    );

    let session_id = parsed["session_id"].as_str().unwrap();
    let debug_log_path = fixture
        .root
        .join(".agents")
        .join("sessions")
        .join(session_id)
        .join("debug.jsonl");
    assert!(debug_log_path.is_file(), "expected always-on debug.jsonl");
    let log_text = fs::read_to_string(&debug_log_path).unwrap();
    let log_lines: Vec<Value> = log_text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(!log_lines.is_empty());

    let session_db_path =
        lh_core::sessions_directory(&fixture.root).join(format!("{session_id}.db"));
    let audit_rows = tokio::runtime::Runtime::new().unwrap().block_on(async {
        let raw = turso::Builder::new_local(session_db_path.to_str().unwrap())
            .build()
            .await
            .unwrap()
            .connect()
            .unwrap();
        let mut rows = raw
            .query(
                "SELECT action_kind, outcome, resource, verdict, call_entry FROM approval_decision",
                (),
            )
            .await
            .unwrap();
        let mut audit_rows = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            audit_rows.push((
                row.get::<String>(0).unwrap(),
                row.get::<String>(1).unwrap(),
                row.get::<String>(2).unwrap(),
                row.get::<String>(3).unwrap(),
                row.get::<i64>(4).unwrap(),
            ));
        }
        drop(raw);
        audit_rows
    });
    let read_audit = audit_rows
        .iter()
        .find(|(_, _, resource, _, _)| resource.ends_with("read-note.txt"))
        .unwrap_or_else(|| panic!("read approval is audited: {audit_rows:?}"));
    assert_eq!(read_audit.0.as_str(), "path-read");
    assert_eq!(read_audit.1.as_str(), "allowed");
    assert_eq!(read_audit.3.as_str(), "static_allow");
    assert!(
        read_audit.4 > 0,
        "read approval links to call_entry: {read_audit:?}"
    );
}

#[tokio::test]
async fn acp_core_memory_and_lua_workflow_end_to_end() {
    let fixture = CoreFixture::new("acp-memory-workflow");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "m1".to_owned(),
                name: "memory".to_owned(),
                args: json!({
                    "action": "remember",
                    "title": "Build note",
                    "type": "decision",
                    "hook": "Use e2e tests",
                    "body": "Only run core E2E tests in CI.",
                    "source": "user"
                }),
            },
            MockTurnReply::ToolCall {
                call_id: "wf1".to_owned(),
                name: "dynamic_workflow".to_owned(),
                args: json!({
                    "name": "mini-flow",
                    "script": "local r = agent{agent = 'explore', prompt = 'Check workspace', label = 'step1'}; return { summary = r }"
                }),
            },
            MockTurnReply::Text {
                text: "Workflow child ok.".to_owned(),
            },
            MockTurnReply::ToolCall {
                call_id: "general1".to_owned(),
                name: "subagent".to_owned(),
                args: json!({"agent":"general","task":"Inspect the workspace","description":"Verify default general agent"}),
            },
            MockTurnReply::Text {
                text: "Default general child completed.".to_owned(),
            },
            MockTurnReply::Text {
                text: "Memory and workflow completed.".to_owned(),
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "");
    fixture.configure_model_async("mock/m1").await;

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
    assert_eq!(init["result"]["protocolVersion"], 1);

    let created = client
        .call(
            "session/new",
            json!({ "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();

    let mut approved_permissions = 0usize;
    let prompt_resp = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "Record memory and run workflow" }]
            }),
            |method, _| {
                if method == "session/request_permission" {
                    approved_permissions += 1;
                    return json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } });
                }
                json!({})
            },
        )
        .await;

    assert_eq!(prompt_resp["result"]["stopReason"], "end_turn");
    assert!(approved_permissions >= 2);

    let index_path = fixture
        .root
        .join(".agents")
        .join("memory")
        .join("MEMORY.md");
    assert!(index_path.is_file(), "expected rebuilt memory MEMORY.md");
    let index_text = fs::read_to_string(&index_path).unwrap();
    assert!(index_text.contains("Build note"));

    let all_requests = server.captured_requests().join("\n");
    assert!(all_requests.contains("Workflow child ok."));
    assert!(all_requests.contains("Default general child completed."));

    let requests = captured_json_requests(&server);
    let first = requests.first().unwrap();
    assert_parent_system_contract(first);
    assert_eq!(
        subagent_agent_enum(first),
        vec!["explore".to_owned(), "general".to_owned()]
    );
    let general_child = requests
        .iter()
        .find(|request| request_system_text(request).contains("You are general"))
        .unwrap_or_else(|| panic!("missing general child provider request: {all_requests}"));
    let mut general_tools = request_tool_names(general_child);
    general_tools.sort();
    assert_eq!(
        general_tools,
        vec![
            "bash".to_owned(),
            "edit".to_owned(),
            "read".to_owned(),
            "write".to_owned()
        ]
    );
    assert!(
        !general_tools.iter().any(|tool| tool == "echo_tag"),
        "extension tool leaked into general child: {general_tools:?}"
    );

    let _ = client.child.kill().await;
}

#[test]
fn exec_subagent_schema_omits_disabled_general_agent() {
    let fixture = CoreFixture::new("exec-disabled-general");
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "schema inspected".to_owned(),
        }],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "");
    fixture.configure_model("mock/m1");
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(fixture.configure_key_async("subagents.general.enabled", "false"));

    let output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "Inspect schema"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let requests = captured_json_requests(&server);
    let first = requests.first().unwrap();
    assert_parent_system_contract(first);
    assert_eq!(subagent_agent_enum(first), vec!["explore".to_owned()]);
}

#[tokio::test]
async fn acp_direct_skill_invocation_expands_into_user_prompt() {
    let fixture = CoreFixture::new("acp-direct-skill");
    let skill_dir = fixture.root.join(".agents/skills/round-five-nested");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: round-five-nested\ndescription: A direct ACP fixture\n---\n\nROUND_FIVE_ACP_SKILL_BODY unique marker.\n",
    )
    .unwrap();
    let nested = fixture.root.join("a/b");
    fs::create_dir_all(&nested).unwrap();

    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "ACP direct skill finished.".to_owned(),
        }],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "");
    fixture.configure_model_async("mock/m1").await;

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
    assert_eq!(init["result"]["protocolVersion"], 1);

    let created = client
        .call(
            "session/new",
            json!({ "cwd": nested, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    client
        .collect_notifications(Duration::from_millis(500))
        .await;
    let available_commands = client
        .notifications
        .iter()
        .find(|msg| {
            msg["method"] == "session/update"
                && msg["params"]["update"]["sessionUpdate"] == "available_commands_update"
        })
        .unwrap_or_else(|| {
            panic!(
                "session/new publishes an available_commands_update notification: {:?}",
                client.notifications
            )
        });
    let commands = available_commands["params"]["update"]["availableCommands"]
        .as_array()
        .unwrap();
    assert!(
        commands
            .iter()
            .any(|command| command["name"] == "round-five-nested"),
        "available commands include exact skill name: {commands:?}"
    );

    let prompt_resp = client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": "/round-five-nested fixture-arg" }]
            }),
            |method, _| {
                if method == "session/request_permission" {
                    return json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } });
                }
                json!({})
            },
        )
        .await;
    assert_eq!(prompt_resp["result"]["stopReason"], "end_turn");

    let mut user_texts = Vec::new();
    for captured in server.captured_requests() {
        let request: Value = serde_json::from_str(&captured).unwrap();
        for message in request["messages"].as_array().into_iter().flatten() {
            if message["role"] != "user" {
                continue;
            }
            match &message["content"] {
                Value::String(text) => user_texts.push(text.clone()),
                Value::Array(parts) => {
                    let text = parts
                        .iter()
                        .filter_map(|part| part["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    user_texts.push(text);
                }
                _ => {}
            }
        }
    }
    assert!(
        user_texts.iter().any(|text| {
            text.contains("ROUND_FIVE_ACP_SKILL_BODY unique marker") && text.contains("fixture-arg")
        }),
        "expanded skill body and arguments appear in user content: {user_texts:?}"
    );

    let _ = client.child.kill().await;
}

#[test]
fn exec_per_model_format_override_dispatches_to_responses_endpoint() {
    let fixture = CoreFixture::new("format-override");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "default format done".to_owned(),
            },
            MockTurnReply::Text {
                text: "responses format done".to_owned(),
            },
            MockTurnReply::Text {
                text: "rule format done".to_owned(),
            },
        ],
        "allow",
    );
    fixture.install_mock_provider_with_format_override(&server.base_url());

    fixture.configure_model("mock/m1");
    let default_output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "Use the default format"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        default_output.status.success(),
        "default format exec failed: {}",
        String::from_utf8_lossy(&default_output.stderr)
    );

    fixture.configure_model("mock/m2");
    let responses_output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "Use the responses format"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        responses_output.status.success(),
        "responses format exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&responses_output.stdout),
        String::from_utf8_lossy(&responses_output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&responses_output.stdout).unwrap();
    assert_eq!(parsed["final_text"], "responses format done");

    fixture.configure_model("mock/m3");
    let rule_output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "Use the rule format"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        rule_output.status.success(),
        "rule format exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&rule_output.stdout),
        String::from_utf8_lossy(&rule_output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&rule_output.stdout).unwrap();
    assert_eq!(parsed["final_text"], "rule format done");

    let paths = server.captured_paths();
    assert!(
        paths.iter().any(|path| path.ends_with("/chat/completions")),
        "default model uses chat completions: {paths:?}"
    );
    assert_eq!(
        paths
            .iter()
            .filter(|path| path.ends_with("/responses"))
            .count(),
        2,
        "static and rule overrides use responses: {paths:?}"
    );
}

#[test]
fn exec_catalog_endpoint_detection_routes_model_to_responses() {
    let fixture = CoreFixture::new("catalog-format-detection");
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "catalog responses done".to_owned(),
        }],
        "allow",
    );
    fixture.install_mock_provider_with_catalog_detection(&server.base_url());
    fixture.configure_model("mock/m4");

    let output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "Use the catalog detected format"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "catalog detection exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(parsed["final_text"], "catalog responses done");
    let paths = server.captured_paths();
    assert!(
        paths.iter().any(|path| path.ends_with("/models")),
        "catalog is fetched before dispatch: {paths:?}"
    );
    assert!(
        paths.iter().any(|path| path.ends_with("/responses")),
        "catalog endpoint detection uses responses: {paths:?}"
    );
}

#[test]
fn exec_persisted_wire_protocol_config_and_per_model_override_dispatch() {
    let fixture = CoreFixture::new("wire-protocol-config");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::Text {
                text: "global protocol responses".to_owned(),
            },
            MockTurnReply::Text {
                text: "global per-model chat".to_owned(),
            },
            MockTurnReply::Text {
                text: "project per-model responses".to_owned(),
            },
        ],
        "allow",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "");
    fixture.configure_model("mock/m1");

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        let project = lh_core::bootstrap::open_project_database(&fixture.root);
        let user = lh_core::bootstrap::open_user_database(&fixture.home);
        let mut writer = lh_core::bootstrap::open_configuration_writer(project, user, Vec::new())
            .await
            .unwrap();
        writer
            .set(
                "protocol",
                "responses",
                lh_core::WriteScope::Global,
                lh_core::TimestampMs(2),
            )
            .await
            .unwrap();
    });

    let global_cfg_out = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "Use global protocol key"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        global_cfg_out.status.success(),
        "global protocol exec failed: {}",
        String::from_utf8_lossy(&global_cfg_out.stderr)
    );
    let parsed: Value = serde_json::from_slice(&global_cfg_out.stdout).unwrap();
    assert_eq!(parsed["final_text"], "global protocol responses");

    rt.block_on(async {
        let project = lh_core::bootstrap::open_project_database(&fixture.root);
        let user = lh_core::bootstrap::open_user_database(&fixture.home);
        let store = lh_core::bootstrap::open_model_protocol_store(&project, &user);
        store
            .set(
                lh_core::WriteScope::Global,
                "mock/m1",
                lh_core::WireProtocol::ChatCompletions,
                lh_core::TimestampMs(3),
            )
            .await
            .unwrap();
    });

    let global_model_out = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "Use global per-model override"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        global_model_out.status.success(),
        "global per-model override exec failed: {}",
        String::from_utf8_lossy(&global_model_out.stderr)
    );
    let parsed: Value = serde_json::from_slice(&global_model_out.stdout).unwrap();
    assert_eq!(parsed["final_text"], "global per-model chat");

    rt.block_on(async {
        let project = lh_core::bootstrap::open_project_database(&fixture.root);
        let user = lh_core::bootstrap::open_user_database(&fixture.home);
        let store = lh_core::bootstrap::open_model_protocol_store(&project, &user);
        store
            .set(
                lh_core::WriteScope::Project,
                "mock/m1",
                lh_core::WireProtocol::Responses,
                lh_core::TimestampMs(4),
            )
            .await
            .unwrap();
    });

    let project_model_out = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "Use project per-model override"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        project_model_out.status.success(),
        "project per-model override exec failed: {}",
        String::from_utf8_lossy(&project_model_out.stderr)
    );
    let parsed: Value = serde_json::from_slice(&project_model_out.stdout).unwrap();
    assert_eq!(parsed["final_text"], "project per-model responses");

    let paths = server.captured_paths();
    assert_eq!(
        paths.len(),
        3,
        "expected exactly 3 wire requests: {paths:?}"
    );
    assert!(
        paths[0].ends_with("/responses"),
        "global protocol=responses routes to /responses: {paths:?}"
    );
    assert!(
        paths[1].ends_with("/chat/completions"),
        "global model_protocol=chat-completions overrides global protocol: {paths:?}"
    );
    assert!(
        paths[2].ends_with("/responses"),
        "project model_protocol=responses overrides global model_protocol: {paths:?}"
    );
}
