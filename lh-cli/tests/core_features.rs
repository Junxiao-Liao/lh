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
    ToolCallRaw {
        call_id: String,
        name: String,
        raw_args: String,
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
            write_tool_call_reply(&mut stream, &call_id, &name, &args.to_string());
        }
        MockTurnReply::ToolCallRaw {
            call_id,
            name,
            raw_args,
        } => {
            write_tool_call_reply(&mut stream, &call_id, &name, &raw_args);
        }
    }
}

fn write_tool_call_reply(
    stream: &mut std::net::TcpStream,
    call_id: &str,
    name: &str,
    arguments: &str,
) {
    let event1 = json!({
        "choices": [{
            "delta": {
                "tool_calls": [{
                    "index": 0,
                    "id": call_id,
                    "function": {
                        "name": name,
                        "arguments": arguments,
                    }
                }]
            },
            "finish_reason": "tool_calls"
        }],
        "usage": { "prompt_tokens": 14, "completion_tokens": 7 }
    });
    let sse = format!("data: {event1}\n\ndata: [DONE]\n\n");
    write_http(stream, "text/event-stream", &sse);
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

    fn install_mock_provider_with_api_key(&self, base_url: &str) {
        let ext_src = self.base.join("mock-auth-ext");
        fs::create_dir_all(&ext_src).unwrap();
        fs::write(
            ext_src.join("extension.toml"),
            format!(
                "name = \"mockauth\"\nversion = \"0.1.0\"\nentry = \"main.lua\"\nkinds = []\n\n[provider]\nid = \"mock\"\nbase_url = \"{base_url}\"\nformat = \"chat-completions\"\n[provider.auth]\nkind = \"api-key\"\n[[provider.models]]\nid = \"m1\"\ncontext_window = 32768\ninput_image = false\n"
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
            "install auth mock extension failed: {}",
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

fn request_role_text(request: &Value, role: &str) -> String {
    let mut texts = Vec::new();
    for message in request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["role"] == role)
    {
        match &message["content"] {
            Value::String(text) => texts.push(text.clone()),
            Value::Array(parts) => texts.extend(
                parts
                    .iter()
                    .filter_map(|part| part["text"].as_str().map(str::to_owned)),
            ),
            _ => {}
        }
    }
    texts.join("\n")
}

fn acp_text_prompt(text: &str) -> Value {
    json!({
        "mode": "append",
        "content": [{ "type": "text", "text": text }]
    })
}

fn acp_initialize_params(version: u64) -> Value {
    if version == 1 {
        json!({
            "protocolVersion": 1,
            "clientCapabilities": {}
        })
    } else {
        json!({
            "protocolVersion": 2,
            "info": { "name": "core-features", "version": "0" },
            "capabilities": {}
        })
    }
}

async fn acp_initialize(client: &mut AcpClient, version: u64) -> Value {
    client
        .call("initialize", acp_initialize_params(version), |_, _| {
            json!({})
        })
        .await
}

async fn acp_close(client: &mut AcpClient, session_id: &str) {
    let response = client
        .call(
            "session/close",
            json!({ "sessionId": session_id }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        response.get("error").is_none(),
        "session/close failed: {response}"
    );
}

async fn acp_prompt_text(client: &mut AcpClient, session_id: &str, text: &str) -> Value {
    client
        .call(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": text }]
            }),
            |method, _| {
                if method == "session/request_permission" {
                    return json!({ "outcome": { "outcome": "selected", "optionId": "allow_once" } });
                }
                json!({})
            },
        )
        .await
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

async fn query_i64s(db_path: &std::path::Path, sql: &str) -> Vec<i64> {
    let raw = turso::Builder::new_local(db_path.to_str().unwrap())
        .build()
        .await
        .unwrap()
        .connect()
        .unwrap();
    let mut rows = raw.query(sql, ()).await.unwrap();
    let mut values = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        values.push(row.get::<i64>(0).unwrap());
    }
    values
}

async fn query_count(db_path: &std::path::Path, sql: &str) -> i64 {
    query_i64s(db_path, sql).await.into_iter().next().unwrap()
}

async fn execute_statements(db_path: &std::path::Path, statements: &[&str]) {
    let raw = turso::Builder::new_local(db_path.to_str().unwrap())
        .build()
        .await
        .unwrap()
        .connect()
        .unwrap();
    for statement in statements {
        raw.execute(statement, ())
            .await
            .unwrap_or_else(|error| panic!("{statement} failed in {}: {error}", db_path.display()));
    }
}

async fn user_version(db_path: &std::path::Path) -> i64 {
    query_i64s(db_path, "PRAGMA user_version")
        .await
        .into_iter()
        .next()
        .unwrap()
}

async fn recreate_table_with_legacy_variants(
    db_path: &std::path::Path,
    table: &str,
    replacements: &[(&str, &str)],
) {
    let sql = query_strings(
        db_path,
        &format!("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = '{table}'"),
    )
    .await
    .into_iter()
    .next()
    .unwrap();
    let mut legacy_sql = sql;
    for (current, legacy) in replacements {
        legacy_sql = legacy_sql.replace(current, legacy);
    }
    execute_statements(db_path, &[&format!("DROP TABLE {table}")]).await;
    execute_statements(db_path, &[&legacy_sql]).await;
}

async fn wait_for_background_completion(log_path: &std::path::Path) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let log = fs::read_to_string(log_path).unwrap_or_default();
        if log
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .any(|event| {
                event["kind"] == "task_lifecycle"
                    && event["disposition"] == "background"
                    && event["phase"] == "completed"
                    && event["exit_code"] == 0
            })
        {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "background bash did not complete after cancellation: {log}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn assert_interrupted_runs(
    kind: &str,
    fixture: &CoreFixture,
    session_db_path: &std::path::Path,
) {
    match kind {
        "subagent" => {
            let states = query_strings(session_db_path, "SELECT state FROM child_run").await;
            assert!(
                !states.is_empty() && states.iter().all(|state| state == "interrupted"),
                "subagent child rows are interrupted without running rows: {states:?}"
            );
        }
        "dynamic_workflow" => {
            let dynamic_workflow_states =
                query_strings(session_db_path, "SELECT state FROM dynamic_workflow_run").await;
            assert!(
                !dynamic_workflow_states.is_empty()
                    && dynamic_workflow_states
                        .iter()
                        .all(|state| state == "interrupted"),
                "dynamic_workflow rows are interrupted without running rows: {dynamic_workflow_states:?}"
            );
            let child_states = query_strings(session_db_path, "SELECT state FROM child_run").await;
            assert!(
                !child_states.is_empty() && child_states.iter().all(|state| state == "interrupted"),
                "dynamic_workflow child rows are interrupted without running rows: {child_states:?}"
            );
        }
        "deep_research" => {
            let deep_research_dir = fixture.root.join(".agents/deep_research");
            let databases: Vec<PathBuf> = fs::read_dir(&deep_research_dir)
                .unwrap()
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.extension().is_some_and(|extension| extension == "db"))
                .collect();
            assert_eq!(databases.len(), 1, "deep_research databases: {databases:?}");
            let states = query_strings(&databases[0], "SELECT state FROM deep_research_run").await;
            assert!(
                !states.is_empty() && states.iter().all(|state| state == "interrupted"),
                "deep_research rows are interrupted without running rows: {states:?}"
            );
        }
        _ => unreachable!(),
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
    if !cfg!(windows) {
        assert_interrupted_runs(kind, &fixture, &session_db_path).await;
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
    wait_for_background_completion(
        &lh_core::sessions_directory(&fixture.root)
            .join(&session_id)
            .join("debug.jsonl"),
    )
    .await;
    acp_close(&mut client, &session_id).await;
    drop(client.stdin);
    let status = tokio::time::timeout(Duration::from_secs(10), client.child.wait())
        .await
        .expect("ACP did not exit after EOF")
        .unwrap();
    assert!(status.success(), "ACP exit: {status}");
    assert_interrupted_runs(kind, &fixture, &session_db_path).await;
    let states = query_strings(
        &session_db_path,
        "SELECT state FROM background_task WHERE command LIKE '%cascade-followup%'",
    )
    .await;
    assert_eq!(
        states,
        vec!["completed".to_owned()],
        "followup background states"
    );
}

#[tokio::test]
async fn exec_v1_migration_preserves_schema_data_and_directories() {
    let fixture = CoreFixture::new("v1-migration");
    let legacy_run_id = "research-1234567890-abcdef12";
    let passage_id = "p-deadbeef";
    let passage_text = "MIGRATION_PASSAGE_TEXT retained evidence";
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "seed-deep-research".to_owned(),
                name: "deep_research".to_owned(),
                args: json!({
                    "action": "run",
                    "question": "create a migration schema fixture",
                    "depth": "quick",
                    "search_tools": [],
                    "fetch_tools": []
                }),
            },
            MockTurnReply::Hold,
            MockTurnReply::ToolCall {
                call_id: "migration-read-1".to_owned(),
                name: "deep_research".to_owned(),
                args: json!({
                    "action": "read_passage",
                    "run_id": legacy_run_id,
                    "passage_id": passage_id
                }),
            },
            MockTurnReply::Text {
                text: "migration complete".to_owned(),
            },
            MockTurnReply::ToolCall {
                call_id: "migration-read-2".to_owned(),
                name: "deep_research".to_owned(),
                args: json!({
                    "action": "read_passage",
                    "run_id": legacy_run_id,
                    "passage_id": passage_id
                }),
            },
            MockTurnReply::Text {
                text: "migration complete".to_owned(),
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider_with_api_key(&server.base_url());
    fixture.configure_model_async("mock/m1").await;

    let mut seed = tokio::process::Command::new(env!("CARGO_BIN_EXE_lh"))
        .args([
            "exec",
            "--json",
            "--allow-mutations",
            "create the migration schema fixture",
        ])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .env("LH_API_KEY_MOCK", "fixture-key")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for_mock_requests(&server, 2).await;
    seed.kill().await.unwrap();
    let _ = seed.wait().await;

    let session_db_path = fs::read_dir(lh_core::sessions_directory(&fixture.root))
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .find(|path| path.extension().is_some_and(|extension| extension == "db"))
        .expect("seed session database");
    let session_id = session_db_path
        .file_stem()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let canonical_deep_dir = fixture.root.join(".agents/deep_research");
    let original_deep_db = fs::read_dir(&canonical_deep_dir)
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .find(|path| path.extension().is_some_and(|extension| extension == "db"))
        .expect("seed deep research database");

    let auth = lh_core::bootstrap::open_auth_database(&fixture.home);
    let credentials = lh_core::bootstrap::open_credential_store(auth);
    credentials
        .put(
            "mock",
            "api-key",
            &lh_core::Credential::ApiKey {
                api_key: lh_core::Secret::new("fixture-key"),
            },
            lh_core::TimestampMs(1),
        )
        .await
        .unwrap();

    let project_db_path = fixture.root.join(".agents/config.db");
    recreate_table_with_legacy_variants(
        &project_db_path,
        "project_grant",
        &[
            ("dynamic-workflow-script", "workflow-script"),
            ("dynamic-workflow-fanout", "workflow-fanout"),
        ],
    )
    .await;
    execute_statements(
        &project_db_path,
        &[
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('research.default_depth', 'deep', 101)",
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('deep_research.default_depth', 'very_deep', 102)",
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('research.parallel', 'false', 103)",
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('approval.mode', 'yolo', 104)",
            "INSERT OR REPLACE INTO extension_trust (extension_name, source_hash, trusted_at_ms) VALUES ('workflow:flow', 'legacy-flow-hash', 111)",
            "INSERT OR REPLACE INTO extension_trust (extension_name, source_hash, trusted_at_ms) VALUES ('dynamic-workflow:flow', 'canonical-flow-hash', 112)",
            "INSERT OR REPLACE INTO extension_trust (extension_name, source_hash, trusted_at_ms) VALUES ('workflow:solo', 'legacy-solo-hash', 113)",
            "INSERT INTO project_grant (kind, program, argument_prefix, path_scope, host, agent, model, revision, digest, created_at_ms) VALUES ('workflow-script', NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'legacy-script-digest', 301)",
            "INSERT INTO project_grant (kind, program, argument_prefix, path_scope, host, agent, model, revision, digest, created_at_ms) VALUES ('workflow-fanout', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 302)",
            "PRAGMA user_version = 1",
        ],
    )
    .await;
    let user_db_path = fixture.home.join(".local/share/lh/config.db");
    execute_statements(
        &user_db_path,
        &[
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('research.search_tools', 'legacysearch', 201)",
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('deep_research.search_tools', 'canonicalsearch', 202)",
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('research.fetch_tools', 'legacyfetch', 203)",
            "INSERT OR REPLACE INTO configuration (key, value, updated_at_ms) VALUES ('debug_log.max_files', '7', 204)",
            "PRAGMA user_version = 1",
        ],
    )
    .await;
    let auth_db_path = fixture.home.join(".local/share/lh/auth.db");
    execute_statements(&auth_db_path, &["PRAGMA user_version = 1"]).await;

    for table in ["request_usage", "session_grant", "approval_decision"] {
        let mut replacements = vec![
            ("dynamic-workflow-script", "workflow-script"),
            ("dynamic-workflow-fanout", "workflow-fanout"),
        ];
        if table == "request_usage" {
            replacements.push(("deep_research", "research"));
        }
        recreate_table_with_legacy_variants(&session_db_path, table, &replacements).await;
    }
    execute_statements(
        &session_db_path,
        &[
            "CREATE INDEX index_request_usage_by_kind ON request_usage(kind)",
            "CREATE INDEX index_approval_decision_by_call_entry ON approval_decision(call_entry)",
            "ALTER TABLE dynamic_workflow_run RENAME TO workflow_run",
            "ALTER TABLE dynamic_workflow_child RENAME TO workflow_child",
            "INSERT INTO workflow_run (run_id, name, origin, script, arguments, backend, budget_tokens, state, result, created_at_ms, ended_at_ms) VALUES ('wf-legacy-run', 'legacy-flow', 'model', 'return {}', '{}', NULL, NULL, 'completed', 'legacy workflow result', 401, 402)",
            "INSERT INTO workflow_child (run_id, start_order, prompt_digest, child_session_id, agent, label, report, created_at_ms) VALUES ('wf-legacy-run', 1, 'digest', 'child-legacy', 'explore', 'legacy child', 'legacy child report', 403)",
            "INSERT INTO request_usage (kind, model, leaf_ordinal, uncached_input, cache_read, cache_write, output, reasoning, duration_ms, created_at_ms) VALUES ('research', 'mock/m1', NULL, 1, NULL, NULL, 2, NULL, 3, 404)",
            "INSERT INTO session_grant (kind, program, argument_prefix, path_scope, host, agent, model, revision, digest, created_at_ms) VALUES ('workflow-script', NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'session-script-digest', 405)",
            "INSERT INTO approval_decision (call_entry, action_kind, resource, verdict, reason, outcome, grant_scope, created_at_ms) VALUES (1, 'workflow-script', 'legacy-flow', 'reviewer_allow', NULL, 'allowed', 'session', 406)",
        ],
    )
    .await;
    for index in query_strings(
        &session_db_path,
        "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'workflow_run' AND name NOT LIKE 'sqlite_autoindex%'",
    )
    .await
    {
        execute_statements(
            &session_db_path,
            &[&format!("DROP INDEX IF EXISTS \"{index}\"")],
        )
        .await;
    }
    execute_statements(
        &session_db_path,
        &[
            "CREATE INDEX index_workflow_run_by_state ON workflow_run(state)",
            "PRAGMA user_version = 1",
        ],
    )
    .await;

    let legacy_deep_dir = fixture.root.join(".agents/research");
    let canonical_passage_dir = canonical_deep_dir.join(legacy_run_id).join("passages");
    fs::create_dir_all(&canonical_passage_dir).unwrap();
    fs::write(
        canonical_passage_dir.join(format!("{passage_id}.txt")),
        passage_text,
    )
    .unwrap();
    execute_statements(
        &original_deep_db,
        &[&format!(
            "UPDATE deep_research_run SET run_id = '{legacy_run_id}', state = 'interrupted', stop_reason = 'interrupted', ended_at_ms = 500"
        )],
    )
    .await;
    execute_statements(
        &original_deep_db,
        &[
            "ALTER TABLE deep_research_run RENAME TO research_run",
            "ALTER TABLE deep_research_outline_section RENAME TO research_outline_section",
            "ALTER TABLE deep_research_gap RENAME TO research_gap",
            "ALTER TABLE deep_research_source RENAME TO research_source",
            "ALTER TABLE deep_research_passage RENAME TO research_passage",
            "ALTER TABLE deep_research_step RENAME TO research_step",
            "ALTER TABLE deep_research_verification RENAME TO research_verification",
            "ALTER TABLE deep_research_verification_citation RENAME TO research_verification_citation",
        ],
    )
    .await;
    for (table, index) in [
        (
            "research_passage",
            "index_research_passage_by_canonical_locator ON research_passage(canonical_locator)",
        ),
        (
            "research_verification",
            "index_research_verification_by_pass_number ON research_verification(pass_number)",
        ),
    ] {
        for existing in query_strings(
            &original_deep_db,
            &format!(
                "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = '{table}' AND name NOT LIKE 'sqlite_autoindex%'"
            ),
        )
        .await
        {
            execute_statements(
                &original_deep_db,
                &[&format!("DROP INDEX IF EXISTS \"{existing}\"")],
            )
            .await;
        }
        execute_statements(&original_deep_db, &[&format!("CREATE INDEX {index}")]).await;
    }
    execute_statements(
        &original_deep_db,
        &[
            "INSERT INTO research_passage (passage_id, canonical_locator, excerpt_span, byte_len, file_rel_path, created_at_ms) VALUES ('p-deadbeef', 'https://example.test/evidence', 'lines 1-1', 42, '.agents/research/research-1234567890-abcdef12/passages/p-deadbeef.txt', 501)",
            "INSERT INTO research_verification (pass_number, section_heading, claim_text, verdict, rationale) VALUES (1, 'Evidence', 'legacy claim', 'supported', 'legacy rationale')",
            "PRAGMA user_version = 1",
        ],
    )
    .await;
    let renamed_deep_db = canonical_deep_dir.join(format!("{legacy_run_id}.db"));
    if original_deep_db != renamed_deep_db {
        fs::rename(&original_deep_db, &renamed_deep_db).unwrap();
        for suffix in ["-wal", "-shm"] {
            let mut legacy_sidecar = original_deep_db.as_os_str().to_os_string();
            legacy_sidecar.push(suffix);
            let legacy_sidecar = PathBuf::from(legacy_sidecar);
            if legacy_sidecar.exists() {
                let mut current_sidecar = renamed_deep_db.as_os_str().to_os_string();
                current_sidecar.push(suffix);
                fs::rename(legacy_sidecar, PathBuf::from(current_sidecar)).unwrap();
            }
        }
    }
    fs::rename(&canonical_deep_dir, &legacy_deep_dir).unwrap();

    let user_legacy_workflows = fixture.home.join(".local/share/lh/workflows");
    fs::create_dir_all(&user_legacy_workflows).unwrap();
    fs::write(
        user_legacy_workflows.join("user_flow.lua"),
        "return { summary = 'user legacy' }\n",
    )
    .unwrap();
    let project_legacy_workflows = fixture.root.join(".agents/workflows");
    fs::create_dir_all(&project_legacy_workflows).unwrap();
    fs::write(
        project_legacy_workflows.join("project_flow.lua"),
        "return { summary = 'project legacy' }\n",
    )
    .unwrap();

    for _ in 0..2 {
        let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_lh"))
            .args([
                "exec",
                "--json",
                "--allow-mutations",
                "--session",
                &session_id,
                "verify the migrated state",
            ])
            .current_dir(&fixture.root)
            .env("HOME", &fixture.home)
            .stdin(Stdio::null())
            .output()
            .await
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(0),
            "migration exec failed: stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let parsed: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(parsed["final_text"], "migration complete");
    }

    let migrated_deep_db = canonical_deep_dir.join(format!("{legacy_run_id}.db"));
    for path in [
        &project_db_path,
        &user_db_path,
        &auth_db_path,
        &session_db_path,
        &migrated_deep_db,
    ] {
        assert_eq!(
            user_version(path).await,
            2,
            "schema version for {}",
            path.display()
        );
    }

    let session_tables = query_strings(
        &session_db_path,
        "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
    )
    .await;
    assert!(
        session_tables
            .iter()
            .any(|name| name == "dynamic_workflow_run")
    );
    assert!(
        session_tables
            .iter()
            .any(|name| name == "dynamic_workflow_child")
    );
    assert!(!session_tables.iter().any(|name| name == "workflow_run"));
    assert!(!session_tables.iter().any(|name| name == "workflow_child"));
    let workflow_rows = query_strings(
        &session_db_path,
        "SELECT run_id || '|' || name || '|' || state || '|' || result FROM dynamic_workflow_run",
    )
    .await;
    assert_eq!(
        workflow_rows,
        vec!["wf-legacy-run|legacy-flow|completed|legacy workflow result".to_owned()]
    );
    let workflow_child_rows = query_strings(
        &session_db_path,
        "SELECT run_id || '|' || child_session_id || '|' || report FROM dynamic_workflow_child",
    )
    .await;
    assert_eq!(
        workflow_child_rows,
        vec!["wf-legacy-run|child-legacy|legacy child report".to_owned()]
    );
    assert_eq!(
        query_strings(
            &session_db_path,
            "SELECT kind FROM request_usage WHERE created_at_ms = 404"
        )
        .await,
        vec!["deep_research".to_owned()]
    );
    assert_eq!(
        query_strings(
            &session_db_path,
            "SELECT kind FROM session_grant WHERE digest = 'session-script-digest'"
        )
        .await,
        vec!["dynamic-workflow-script".to_owned()]
    );
    assert_eq!(
        query_strings(
            &session_db_path,
            "SELECT action_kind FROM approval_decision WHERE resource = 'legacy-flow'"
        )
        .await,
        vec!["dynamic-workflow-script".to_owned()]
    );
    let session_indexes = query_strings(
        &session_db_path,
        "SELECT name FROM sqlite_master WHERE type = 'index' ORDER BY name",
    )
    .await;
    assert!(
        session_indexes
            .iter()
            .any(|name| name == "index_dynamic_workflow_run_by_state")
    );
    assert!(
        !session_indexes
            .iter()
            .any(|name| name == "index_workflow_run_by_state")
    );

    let deep_tables = query_strings(
        &migrated_deep_db,
        "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
    )
    .await;
    for table in [
        "deep_research_run",
        "deep_research_outline_section",
        "deep_research_gap",
        "deep_research_source",
        "deep_research_passage",
        "deep_research_step",
        "deep_research_verification",
        "deep_research_verification_citation",
    ] {
        assert!(
            deep_tables.iter().any(|name| name == table),
            "missing {table}: {deep_tables:?}"
        );
    }
    for legacy in [
        "research_run",
        "research_outline_section",
        "research_gap",
        "research_source",
        "research_passage",
        "research_step",
        "research_verification",
        "research_verification_citation",
    ] {
        assert!(
            !deep_tables.iter().any(|name| name == legacy),
            "legacy table remains: {legacy}"
        );
    }
    assert_eq!(
        query_strings(
            &migrated_deep_db,
            "SELECT run_id || '|' || state FROM deep_research_run"
        )
        .await,
        vec![format!("{legacy_run_id}|interrupted")]
    );
    assert_eq!(
        query_strings(
            &migrated_deep_db,
            "SELECT file_rel_path FROM deep_research_passage WHERE passage_id = 'p-deadbeef'"
        )
        .await,
        vec![format!(
            ".agents/deep_research/{legacy_run_id}/passages/{passage_id}.txt"
        )]
    );
    assert_eq!(
        fs::read_to_string(
            canonical_deep_dir
                .join(legacy_run_id)
                .join("passages")
                .join(format!("{passage_id}.txt"))
        )
        .unwrap(),
        passage_text
    );
    assert!(
        server.captured_requests().join("\n").contains(passage_text),
        "read_passage output reached the provider after migration"
    );
    let deep_indexes = query_strings(
        &migrated_deep_db,
        "SELECT name FROM sqlite_master WHERE type = 'index' ORDER BY name",
    )
    .await;
    assert!(
        deep_indexes
            .iter()
            .any(|name| name == "index_deep_research_passage_by_canonical_locator")
    );
    assert!(
        deep_indexes
            .iter()
            .any(|name| name == "index_deep_research_verification_by_pass_number")
    );
    assert!(
        !deep_indexes
            .iter()
            .any(|name| name == "index_research_passage_by_canonical_locator")
    );
    assert!(
        !deep_indexes
            .iter()
            .any(|name| name == "index_research_verification_by_pass_number")
    );

    let project_rows = query_strings(
        &project_db_path,
        "SELECT key || '=' || value || '@' || updated_at_ms FROM configuration ORDER BY key",
    )
    .await;
    assert!(
        project_rows
            .iter()
            .any(|row| row == "deep_research.default_depth=very_deep@102"),
        "{project_rows:?}"
    );
    assert!(
        project_rows
            .iter()
            .any(|row| row == "deep_research.parallel=false@103"),
        "{project_rows:?}"
    );
    assert!(
        project_rows
            .iter()
            .any(|row| row == "approval.mode=yolo@104"),
        "{project_rows:?}"
    );
    assert_eq!(
        query_count(
            &project_db_path,
            "SELECT COUNT(*) FROM configuration WHERE substr(key, 1, 9) = 'research.'"
        )
        .await,
        0
    );
    let user_rows = query_strings(
        &user_db_path,
        "SELECT key || '=' || value || '@' || updated_at_ms FROM configuration ORDER BY key",
    )
    .await;
    assert!(
        user_rows
            .iter()
            .any(|row| row == "deep_research.search_tools=canonicalsearch@202"),
        "{user_rows:?}"
    );
    assert!(
        user_rows
            .iter()
            .any(|row| row == "deep_research.fetch_tools=legacyfetch@203"),
        "{user_rows:?}"
    );
    assert!(
        user_rows
            .iter()
            .any(|row| row == "debug_log.max_files=7@204"),
        "{user_rows:?}"
    );
    assert_eq!(
        query_count(
            &user_db_path,
            "SELECT COUNT(*) FROM configuration WHERE substr(key, 1, 9) = 'research.'"
        )
        .await,
        0
    );

    let grant_rows = query_strings(
        &project_db_path,
        "SELECT kind || ':' || COALESCE(digest, '-') FROM project_grant ORDER BY created_at_ms",
    )
    .await;
    assert!(
        grant_rows
            .iter()
            .any(|row| row == "dynamic-workflow-script:legacy-script-digest"),
        "{grant_rows:?}"
    );
    assert!(
        grant_rows
            .iter()
            .any(|row| row == "dynamic-workflow-fanout:-"),
        "{grant_rows:?}"
    );
    let trust_rows = query_strings(
        &project_db_path,
        "SELECT extension_name || '=' || source_hash FROM extension_trust ORDER BY extension_name",
    )
    .await;
    assert!(
        trust_rows
            .iter()
            .any(|row| row == "dynamic-workflow:flow=canonical-flow-hash"),
        "{trust_rows:?}"
    );
    assert!(
        trust_rows
            .iter()
            .any(|row| row == "dynamic-workflow:solo=legacy-solo-hash"),
        "{trust_rows:?}"
    );
    assert!(
        !trust_rows.iter().any(|row| row.starts_with("workflow:")),
        "{trust_rows:?}"
    );
    assert!(
        !trust_rows
            .iter()
            .any(|row| row == "dynamic-workflow:flow=legacy-flow-hash"),
        "{trust_rows:?}"
    );
    assert_eq!(
        query_strings(
            &auth_db_path,
            "SELECT api_key FROM credential WHERE provider_id = 'mock' AND auth_method = 'api-key'"
        )
        .await,
        vec!["fixture-key".to_owned()]
    );

    let discovered = lh_core::discover_dynamic_workflows(&fixture.home, &fixture.root);
    for (name, directory) in [
        (
            "user_flow",
            fixture.home.join(".local/share/lh/dynamic_workflows"),
        ),
        (
            "project_flow",
            fixture.root.join(".agents/dynamic_workflows"),
        ),
    ] {
        assert!(directory.join(format!("{name}.lua")).is_file());
        assert!(discovered.iter().any(|file| file.name == name));
    }
    assert!(!user_legacy_workflows.exists());
    assert!(!project_legacy_workflows.exists());
    assert!(!legacy_deep_dir.exists());

    execute_statements(
        &session_db_path,
        &[
            "ALTER TABLE dynamic_workflow_run RENAME TO workflow_run",
            "ALTER TABLE dynamic_workflow_child RENAME TO workflow_child",
            "CREATE TABLE dynamic_workflow_child (sentinel TEXT)",
            "INSERT INTO dynamic_workflow_child VALUES ('do not overwrite')",
            "PRAGMA user_version = 1",
        ],
    )
    .await;
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_lh"))
        .args([
            "exec",
            "--json",
            "--allow-mutations",
            "--session",
            &session_id,
            "refuse conflicting migration",
        ])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .await
        .unwrap();
    assert_ne!(
        output.status.code(),
        Some(0),
        "conflicting migration unexpectedly succeeded: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(user_version(&session_db_path).await, 1);
    assert_eq!(
        query_strings(
            &session_db_path,
            "SELECT sentinel FROM dynamic_workflow_child"
        )
        .await,
        vec!["do not overwrite".to_owned()]
    );
    assert_eq!(
        query_count(
            &session_db_path,
            "SELECT COUNT(*) FROM workflow_run WHERE run_id = 'wf-legacy-run'"
        )
        .await,
        1
    );
    assert_eq!(
        query_count(
            &session_db_path,
            "SELECT COUNT(*) FROM workflow_child WHERE run_id = 'wf-legacy-run'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn exec_future_schema_version_is_refused() {
    let fixture = CoreFixture::new("future-schema");
    fixture.configure_model_async("mock/m1").await;
    let project_db_path = fixture.root.join(".agents/config.db");
    execute_statements(&project_db_path, &["PRAGMA user_version = 3"]).await;
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "must refuse future schema"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .await
        .unwrap();
    assert_ne!(output.status.code(), Some(0));
    let output_text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output_text.contains("uses schema version 3")
            && output_text.contains("supports up to version 2"),
        "future schema error: {output_text}"
    );
    assert_eq!(user_version(&project_db_path).await, 3);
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
            "script": "local r = agent{agent = 'explore', prompt = 'hold dynamic_workflow child open', label = 'dynamic_workflow child'}; return { summary = r }"
        }),
    )
    .await;
}

#[tokio::test]
async fn acp_cascade_cancel_deep_research() {
    run_cascade_cancel_fixture(
        "deep_research",
        json!({
            "action": "run",
            "question": "hold deep_research provider open",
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
    assert_eq!(
        explore_tools,
        vec!["bash".to_owned(), "memory".to_owned(), "read".to_owned()]
    );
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
async fn acp_core_memory_and_lua_dynamic_workflow_end_to_end() {
    let fixture = CoreFixture::new("acp-memory-dynamic_workflow");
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
                text: "dynamic workflow child ok.".to_owned(),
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
                text: "Memory and dynamic_workflow completed.".to_owned(),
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
                "prompt": [{ "type": "text", "text": "Record memory and run dynamic_workflow" }]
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
    assert!(all_requests.contains("dynamic workflow child ok."));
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
            "memory".to_owned(),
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
async fn acp_system_prompt_capabilities_and_validation_v1_v2() {
    let fixture = CoreFixture::new("acp-system-prompt-validation");
    for version in [1, 2] {
        let mut client = AcpClient::spawn(&fixture).await;
        let init = acp_initialize(&mut client, version).await;
        assert!(
            init.get("error").is_none(),
            "v{version} initialize failed: {init}"
        );
        if version == 1 {
            let capabilities = &init["result"]["agentCapabilities"];
            assert_eq!(capabilities["mcpCapabilities"]["stdio"], false);
            assert_eq!(
                capabilities["sessionCapabilities"]["systemPrompt"],
                json!({})
            );
            assert_eq!(capabilities["sessionCapabilities"]["fork"], json!({}));
        } else {
            let capabilities = &init["result"]["capabilities"];
            assert_eq!(capabilities["session"]["systemPrompt"], json!({}));
            assert_eq!(capabilities["session"]["fork"], json!({}));
            assert!(capabilities["session"].get("mcp").is_none());
        }

        for system_prompt in [
            json!({
                "mode": "override",
                "content": [{ "type": "text", "text": "replacement" }]
            }),
            json!({
                "mode": "append",
                "content": [{ "type": "image", "data": "AA==", "mimeType": "image/png" }]
            }),
        ] {
            let response = client
                .call(
                    "session/new",
                    json!({
                        "cwd": fixture.root,
                        "mcpServers": [],
                        "systemPrompt": system_prompt
                    }),
                    |_, _| json!({}),
                )
                .await;
            assert_eq!(
                response["error"]["code"], -32602,
                "v{version} invalid systemPrompt response: {response}"
            );
        }
        let _ = client.child.kill().await;
    }
}

#[tokio::test]
async fn acp_system_prompt_append_resume_load_replace_and_fork_v1() {
    let fixture = CoreFixture::new("acp-system-prompt-v1");
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "system prompt fixture reply".to_owned(),
        }],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "");
    fixture.configure_model_async("mock/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    let init = acp_initialize(&mut client, 1).await;
    assert!(init.get("error").is_none(), "initialize failed: {init}");
    let created = client
        .call(
            "session/new",
            json!({
                "cwd": fixture.root,
                "mcpServers": [],
                "systemPrompt": {
                    "mode": "append",
                    "content": [
                        { "type": "text", "text": "ACP_SYSTEM_ONE" },
                        { "type": "text", "text": "   " },
                        { "type": "text", "text": "ACP_SYSTEM_TWO" }
                    ]
                }
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        created.get("error").is_none(),
        "session/new failed: {created}"
    );
    let source_id = created["result"]["sessionId"].as_str().unwrap().to_owned();

    let response = acp_prompt_text(&mut client, &source_id, "first clean user message").await;
    assert!(
        response.get("error").is_none(),
        "initial prompt failed: {response}"
    );
    acp_close(&mut client, &source_id).await;

    let resumed = client
        .call(
            "session/resume",
            json!({ "sessionId": source_id, "cwd": fixture.root }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        resumed.get("error").is_none(),
        "omitted-prompt resume failed: {resumed}"
    );
    let response = acp_prompt_text(&mut client, &source_id, "resume user message").await;
    assert!(
        response.get("error").is_none(),
        "resume prompt failed: {response}"
    );
    acp_close(&mut client, &source_id).await;

    let loaded = client
        .call(
            "session/load",
            json!({ "sessionId": source_id, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        loaded.get("error").is_none(),
        "omitted-prompt load failed: {loaded}"
    );
    let response = acp_prompt_text(&mut client, &source_id, "load user message").await;
    assert!(
        response.get("error").is_none(),
        "load prompt failed: {response}"
    );
    acp_close(&mut client, &source_id).await;

    let replaced = client
        .call(
            "session/resume",
            json!({
                "sessionId": source_id,
                "cwd": fixture.root,
                "systemPrompt": acp_text_prompt("ACP_SYSTEM_REPLACEMENT")
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        replaced.get("error").is_none(),
        "replacement resume failed: {replaced}"
    );
    let response = acp_prompt_text(&mut client, &source_id, "replacement user message").await;
    assert!(
        response.get("error").is_none(),
        "replacement prompt failed: {response}"
    );
    acp_close(&mut client, &source_id).await;

    let forked = client
        .call(
            "session/fork",
            json!({ "sessionId": source_id, "cwd": fixture.root, "mcpServers": [] }),
            |_, _| json!({}),
        )
        .await;
    assert!(forked.get("error").is_none(), "fork failed: {forked}");
    let inherited_fork_id = forked["result"]["sessionId"].as_str().unwrap().to_owned();
    let response = acp_prompt_text(&mut client, &inherited_fork_id, "inherited fork message").await;
    assert!(
        response.get("error").is_none(),
        "inherited fork prompt failed: {response}"
    );
    acp_close(&mut client, &inherited_fork_id).await;

    let forked = client
        .call(
            "session/fork",
            json!({
                "sessionId": source_id,
                "cwd": fixture.root,
                "mcpServers": [],
                "systemPrompt": acp_text_prompt("ACP_SYSTEM_FORK")
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        forked.get("error").is_none(),
        "explicit fork failed: {forked}"
    );
    let explicit_fork_id = forked["result"]["sessionId"].as_str().unwrap().to_owned();
    let response = acp_prompt_text(&mut client, &explicit_fork_id, "explicit fork message").await;
    assert!(
        response.get("error").is_none(),
        "explicit fork prompt failed: {response}"
    );
    acp_close(&mut client, &explicit_fork_id).await;

    let resumed = client
        .call(
            "session/resume",
            json!({ "sessionId": source_id, "cwd": fixture.root }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        resumed.get("error").is_none(),
        "source resume after fork failed: {resumed}"
    );
    let response = acp_prompt_text(&mut client, &source_id, "source after fork message").await;
    assert!(
        response.get("error").is_none(),
        "source after fork prompt failed: {response}"
    );

    let requests = captured_json_requests(&server);
    assert!(
        requests.len() >= 7,
        "expected at least seven provider requests, got {}",
        requests.len()
    );
    let first_system = request_system_text(&requests[0]);
    let first_one = first_system.find("ACP_SYSTEM_ONE").unwrap();
    let first_two = first_system.find("ACP_SYSTEM_TWO").unwrap();
    let skills = first_system
        .find("Skills (load with the skill tool):")
        .unwrap_or_else(|| panic!("missing skills section in system prompt: {first_system}"));
    assert!(first_one < first_two && first_two < skills);
    assert!(!first_system.contains("   \nACP_SYSTEM_TWO"));
    assert!(!request_role_text(&requests[0], "user").contains("ACP_SYSTEM_ONE"));
    assert!(!request_role_text(&requests[0], "user").contains("ACP_SYSTEM_TWO"));

    for index in [1, 2] {
        let system = request_system_text(&requests[index]);
        assert!(system.contains("ACP_SYSTEM_ONE"));
        assert!(system.contains("ACP_SYSTEM_TWO"));
    }

    let replacement = request_system_text(&requests[3]);
    assert_eq!(replacement.matches("ACP_SYSTEM_REPLACEMENT").count(), 1);
    assert!(!replacement.contains("ACP_SYSTEM_ONE"));
    assert!(!replacement.contains("ACP_SYSTEM_TWO"));

    let inherited_fork = request_system_text(&requests[4]);
    assert_eq!(inherited_fork.matches("ACP_SYSTEM_REPLACEMENT").count(), 1);
    assert!(!inherited_fork.contains("ACP_SYSTEM_FORK"));

    let explicit_fork = request_system_text(&requests[5]);
    assert_eq!(explicit_fork.matches("ACP_SYSTEM_FORK").count(), 1);
    assert!(!explicit_fork.contains("ACP_SYSTEM_REPLACEMENT"));

    let source_after_fork = request_system_text(&requests[6]);
    assert_eq!(
        source_after_fork.matches("ACP_SYSTEM_REPLACEMENT").count(),
        1
    );
    assert!(!source_after_fork.contains("ACP_SYSTEM_FORK"));

    let _ = client.child.kill().await;
}

#[tokio::test]
async fn acp_system_prompt_resume_inherits_sections_v2() {
    let fixture = CoreFixture::new("acp-system-prompt-v2");
    let server = MockLlmServer::start(
        vec![MockTurnReply::Text {
            text: "v2 system prompt fixture reply".to_owned(),
        }],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "");
    fixture.configure_model_async("mock/m1").await;

    let mut client = AcpClient::spawn(&fixture).await;
    let init = acp_initialize(&mut client, 2).await;
    assert!(init.get("error").is_none(), "initialize failed: {init}");
    let created = client
        .call(
            "session/new",
            json!({
                "cwd": fixture.root,
                "mcpServers": [],
                "systemPrompt": acp_text_prompt("ACP_SYSTEM_V2")
            }),
            |_, _| json!({}),
        )
        .await;
    assert!(
        created.get("error").is_none(),
        "session/new failed: {created}"
    );
    let session_id = created["result"]["sessionId"].as_str().unwrap().to_owned();
    let response = acp_prompt_text(&mut client, &session_id, "v2 first user message").await;
    assert!(
        response.get("error").is_none(),
        "initial v2 prompt failed: {response}"
    );
    wait_for_mock_requests(&server, 1).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    acp_close(&mut client, &session_id).await;
    let resumed = client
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
    assert!(
        resumed.get("error").is_none(),
        "v2 resume failed: {resumed}"
    );
    let response = acp_prompt_text(&mut client, &session_id, "v2 resumed user message").await;
    assert!(
        response.get("error").is_none(),
        "resumed v2 prompt failed: {response}"
    );
    wait_for_mock_requests(&server, 2).await;

    let requests = captured_json_requests(&server);
    assert!(
        requests.len() >= 2,
        "expected two provider requests, got {}",
        requests.len()
    );
    for request in &requests[..2] {
        assert!(request_system_text(request).contains("ACP_SYSTEM_V2"));
        assert!(!request_role_text(request, "user").contains("ACP_SYSTEM_V2"));
    }

    let _ = client.child.kill().await;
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

#[test]
fn exec_read_reports_exact_path_kinds_and_empty_offset() {
    let fixture = CoreFixture::new("read-path-kinds");
    fs::create_dir_all(fixture.root.join("subdir")).unwrap();
    fs::write(fixture.root.join("empty.txt"), "").unwrap();

    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "rk1".to_owned(),
                name: "read".to_owned(),
                args: json!({ "path": "subdir" }),
            },
            MockTurnReply::ToolCall {
                call_id: "rk2".to_owned(),
                name: "read".to_owned(),
                args: json!({ "path": "missing-file.txt" }),
            },
            MockTurnReply::ToolCall {
                call_id: "rk3".to_owned(),
                name: "read".to_owned(),
                args: json!({ "path": "empty.txt", "offset": 5 }),
            },
            MockTurnReply::Text {
                text: "read path kinds done".to_owned(),
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "return {}\n");
    fixture.configure_model("mock/m1");

    let output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "--allow-mutations", "Check read errors"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let all_requests = server.captured_requests().join("\n");
    assert!(
        all_requests.contains(
            "subdir is a directory, not a file; use bash (e.g. ls) to inspect directories"
        ),
        "directory rejection reaches the model: {all_requests}"
    );
    assert!(
        all_requests.contains("missing-file.txt does not exist"),
        "missing file rejection reaches the model: {all_requests}"
    );
    assert!(
        all_requests.contains("empty.txt is empty (0 lines); requested offset 5 is past EOF"),
        "empty file offset rejection reaches the model: {all_requests}"
    );
}

#[cfg(unix)]
#[test]
fn exec_read_reports_broken_symlink() {
    let fixture = CoreFixture::new("read-broken-symlink");
    std::os::unix::fs::symlink("missing-target.txt", fixture.root.join("broken-link")).unwrap();

    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "bs1".to_owned(),
                name: "read".to_owned(),
                args: json!({ "path": "broken-link" }),
            },
            MockTurnReply::Text {
                text: "broken symlink done".to_owned(),
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "return {}\n");
    fixture.configure_model("mock/m1");

    let output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "--allow-mutations", "Check symlink error"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let all_requests = server.captured_requests().join("\n");
    assert!(
        all_requests
            .contains("broken-link is a broken symlink (target missing-target.txt does not exist)"),
        "broken symlink rejection reaches the model: {all_requests}"
    );
}

#[test]
fn exec_bash_rejects_unknown_keys_without_running() {
    let fixture = CoreFixture::new("bash-unknown-keys");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "bk1".to_owned(),
                name: "bash".to_owned(),
                args: json!({ "command": "touch cwd-marker.txt", "cwd": "sub" }),
            },
            MockTurnReply::Text {
                text: "bash unknown keys done".to_owned(),
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "return {}\n");
    fixture.configure_model("mock/m1");

    let output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args([
            "exec",
            "--json",
            "--allow-mutations",
            "Check bash strict keys",
        ])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let all_requests = server.captured_requests().join("\n");
    assert!(
        all_requests.contains(
            "unknown argument(s) for bash: cwd; valid arguments are: action, command, cursor, description, disposition, task_id, timeout (to run in a subdirectory, cd inside command)"
        ),
        "unknown-key rejection reaches the model: {all_requests}"
    );
    assert!(
        !fixture.root.join("cwd-marker.txt").exists(),
        "rejected command must never execute"
    );
}

#[test]
fn exec_write_rejects_directory_target() {
    let fixture = CoreFixture::new("write-directory");
    fs::create_dir_all(fixture.root.join("subdir")).unwrap();
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "wd1".to_owned(),
                name: "write".to_owned(),
                args: json!({ "path": "subdir", "content": "never written" }),
            },
            MockTurnReply::Text {
                text: "write directory done".to_owned(),
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "return {}\n");
    fixture.configure_model("mock/m1");

    let output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args([
            "exec",
            "--json",
            "--allow-mutations",
            "Check write directory error",
        ])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let all_requests = server.captured_requests().join("\n");
    assert!(
        all_requests.contains("subdir is a directory, not a file"),
        "write directory rejection reaches the model: {all_requests}"
    );
}

#[test]
fn exec_edit_reports_directory_and_empty_old_text() {
    let fixture = CoreFixture::new("edit-directory-empty");
    fs::create_dir_all(fixture.root.join("subdir")).unwrap();

    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "ed1".to_owned(),
                name: "edit".to_owned(),
                args: json!({
                    "files": [{
                        "path": "subdir",
                        "edits": [{ "old_text": "anything", "new_text": "other" }]
                    }]
                }),
            },
            MockTurnReply::ToolCall {
                call_id: "ed2".to_owned(),
                name: "edit".to_owned(),
                args: json!({
                    "files": [{
                        "path": "note.txt",
                        "edits": [{ "old_text": "", "new_text": "replacement" }]
                    }]
                }),
            },
            MockTurnReply::Text {
                text: "edit errors done".to_owned(),
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "return {}\n");
    fixture.configure_model("mock/m1");

    let output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args(["exec", "--json", "--allow-mutations", "Check edit errors"])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let all_requests = server.captured_requests().join("\n");
    assert!(
        all_requests.contains("subdir is a directory, not a file"),
        "edit directory rejection reaches the model: {all_requests}"
    );
    assert!(
        all_requests.contains(
            "old_text must be a non-empty string (use write to create or overwrite a file)"
        ),
        "empty old_text rejection reaches the model: {all_requests}"
    );
}

#[test]
fn exec_edit_mismatch_returns_nearby_lines_not_file_head() {
    let fixture = CoreFixture::new("edit-mismatch-window");
    let mut lines: Vec<String> = (1..=100).map(|n| format!("line {n:03}")).collect();
    lines[59] = "unique-marker-needle".to_owned();
    fs::write(fixture.root.join("long.txt"), lines.join("\n") + "\n").unwrap();

    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "mw1".to_owned(),
                name: "edit".to_owned(),
                args: json!({
                    "files": [{
                        "path": "long.txt",
                        "edits": [{
                            "old_text": "unique-marker-needle\nwrong second line",
                            "new_text": "replacement"
                        }]
                    }]
                }),
            },
            MockTurnReply::Text {
                text: "mismatch window done".to_owned(),
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "return {}\n");
    fixture.configure_model("mock/m1");

    let output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args([
            "exec",
            "--json",
            "--allow-mutations",
            "Check edit mismatch window",
        ])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let all_requests = server.captured_requests().join("\n");
    assert!(
        all_requests.contains("Lines 40-79 of 100:"),
        "mismatch window centers on the closest match: {all_requests}"
    );
    assert!(
        all_requests.contains("unique-marker-needle"),
        "the anchor line appears in the window: {all_requests}"
    );
    assert!(
        !all_requests.contains("No close match was found"),
        "anchored windows do not use the fallback label: {all_requests}"
    );
}

#[test]
fn exec_edit_reports_stale_deleted_revision() {
    let fixture = CoreFixture::new("edit-stale-deleted");
    fs::write(fixture.root.join("victim.txt"), "first\nsecond\n").unwrap();
    {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(fixture.configure_key_async("edit.mode", "patch"));
    }

    let diff = "--- a/victim.txt\n\
+++ /dev/null\n\
--- a/victim.txt\n\
+++ b/victim.txt\n\
@@ -1,2 +1,2 @@\n\
-first\n\
-second\n\
+firstx\n\
+secondx\n";

    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "sd1".to_owned(),
                name: "edit".to_owned(),
                args: json!({ "diff": diff }),
            },
            MockTurnReply::Text {
                text: "stale deleted done".to_owned(),
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "return {}\n");
    fixture.configure_model("mock/m1");

    let output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args([
            "exec",
            "--json",
            "--allow-mutations",
            "Check stale deleted edit",
        ])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let all_requests = server.captured_requests().join("\n");
    assert!(
        all_requests.contains("victim.txt was deleted since it was last read (expected revision"),
        "stale-deleted message reaches the model: {all_requests}"
    );
    assert!(
        all_requests.contains("use write if you intend to recreate it"),
        "recreate guidance reaches the model: {all_requests}"
    );
    assert!(
        !all_requests.contains("is now )"),
        "no empty actual revision is rendered: {all_requests}"
    );
}

#[test]
fn exec_delegation_tools_reject_unknown_keys() {
    let fixture = CoreFixture::new("delegation-unknown-keys");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCall {
                call_id: "dk1".to_owned(),
                name: "subagent".to_owned(),
                args: json!({ "task": "inspect", "bogus": 1 }),
            },
            MockTurnReply::ToolCall {
                call_id: "dk2".to_owned(),
                name: "deep_research".to_owned(),
                args: json!({ "action": "list", "bogus": 1 }),
            },
            MockTurnReply::ToolCall {
                call_id: "dk3".to_owned(),
                name: "dynamic_workflow".to_owned(),
                args: json!({ "script": "return {}", "bogus": 1 }),
            },
            MockTurnReply::Text {
                text: "delegation keys done".to_owned(),
            },
        ],
        "ALLOW",
    );
    fixture.install_mock_provider_with_tool(&server.base_url(), "return {}\n");
    fixture.configure_model("mock/m1");

    let output = Command::new(env!("CARGO_BIN_EXE_lh"))
        .args([
            "exec",
            "--json",
            "--allow-mutations",
            "Check delegation strict keys",
        ])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let all_requests = server.captured_requests().join("\n");
    assert!(
        all_requests.contains(
            "unknown argument(s) for subagent: bogus; valid arguments are: agent, background, child_id, description, model, task"
        ),
        "subagent unknown-key rejection reaches the model: {all_requests}"
    );
    assert!(
        all_requests.contains(
            "unknown argument(s) for deep_research: bogus; valid arguments are: action, context, depth, fetch_tools, parallel, passage_id, question, resume, run_id, search_tools, token_budget"
        ),
        "deep_research unknown-key rejection reaches the model: {all_requests}"
    );
    assert!(
        all_requests.contains(
            "unknown argument(s) for dynamic_workflow: bogus; valid arguments are: arguments, budget_tokens, name, resume, script"
        ),
        "dynamic_workflow unknown-key rejection reaches the model: {all_requests}"
    );
    assert!(
        all_requests.contains(": rejected"),
        "validation failures render as rejections: {all_requests}"
    );
}

#[test]
fn exec_malformed_json_arguments_rejected_without_effects() {
    let fixture = CoreFixture::new("malformed-json-args");
    let server = MockLlmServer::start(
        vec![
            MockTurnReply::ToolCallRaw {
                call_id: "mj1".to_owned(),
                name: "echo_tag".to_owned(),
                raw_args: "{\"tag\": ".to_owned(),
            },
            MockTurnReply::Text {
                text: "malformed json done".to_owned(),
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
        .args([
            "exec",
            "--json",
            "--allow-mutations",
            "Check malformed json",
        ])
        .current_dir(&fixture.root)
        .env("HOME", &fixture.home)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "exec failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let all_requests = server.captured_requests().join("\n");
    assert!(
        all_requests.contains("arguments are missing or malformed JSON"),
        "malformed rejection reaches the model: {all_requests}"
    );
    assert!(
        !all_requests.contains("lua-tag:"),
        "the extension tool never executes with malformed arguments: {all_requests}"
    );
    assert!(
        !all_requests.contains("changes may have applied"),
        "no side effects are reported for malformed arguments: {all_requests}"
    );
}
