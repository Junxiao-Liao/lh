use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use axum::{
    body::{Body, Bytes},
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::Response,
    routing::post,
};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::mock_llm::{MockLlmServer, ServerHandle};

use super::workspace::TestFixture;

#[derive(Clone, Copy)]
pub enum ConnectionLoss {
    BeforeTheAnswer,
    WithinTheAnswer,
}

struct McpMockState {
    calls: Mutex<Vec<Value>>,
    next_connection_loss: Mutex<Option<ConnectionLoss>>,
    headers: Mutex<Vec<Vec<(String, String)>>>,
    session: AtomicU64,
    token_checked_on_every_request: Mutex<Option<String>>,
    tools: Mutex<Vec<Value>>,
    answers_as_event_stream: AtomicBool,
    never_answers_calls: AtomicBool,
    refusal: Mutex<Option<String>>,
    client_answers: watch::Sender<Vec<Value>>,
}

impl McpMockState {
    fn listed_tools(&self) -> Vec<Value> {
        self.tools
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn answer(&self, payload: &Value, session_id: Option<String>) -> Response {
        if self.answers_as_event_stream.load(Ordering::SeqCst) {
            answer_after_the_client_answers(payload, self.client_answers.subscribe())
        } else {
            mcp_json_response(payload, session_id)
        }
    }

    fn session_id(&self) -> Option<String> {
        self.required_token()
            .is_none()
            .then(|| format!("mock-session-{}", self.session.load(Ordering::SeqCst)))
    }

    fn required_token(&self) -> Option<String> {
        self.token_checked_on_every_request
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn record(&self, headers: &HeaderMap, request: &Value) {
        let headers = headers
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    value.to_str().unwrap_or("").to_owned(),
                )
            })
            .collect();
        self.headers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(headers);
        self.calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(request.clone());
    }

    fn accepts_token(&self, headers: &HeaderMap) -> bool {
        self.required_token().is_none_or(|token| {
            headers
                .get(header::AUTHORIZATION)
                .is_some_and(|sent| sent.as_bytes() == format!("Bearer {token}").as_bytes())
        })
    }
}

pub struct MockMcpHttpServer {
    base_url: String,
    state: Arc<McpMockState>,
    _server: ServerHandle,
}

impl MockMcpHttpServer {
    pub fn start(tools: Vec<Value>) -> Self {
        let state = Arc::new(McpMockState {
            calls: Mutex::new(Vec::new()),
            next_connection_loss: Mutex::new(None),
            headers: Mutex::new(Vec::new()),
            session: AtomicU64::new(1),
            token_checked_on_every_request: Mutex::new(None),
            tools: Mutex::new(tools),
            answers_as_event_stream: AtomicBool::new(false),
            never_answers_calls: AtomicBool::new(false),
            refusal: Mutex::new(None),
            client_answers: watch::Sender::new(Vec::new()),
        });
        let app = axum::Router::new()
            .route("/mcp", post(mcp_http_handler))
            .with_state(Arc::clone(&state));
        let server = ServerHandle::start(app);
        Self {
            base_url: server.base_url.clone(),
            state,
            _server: server,
        }
    }

    pub fn mcp_url(&self) -> String {
        format!("{}/mcp", self.base_url)
    }

    pub fn recorded_calls(&self) -> Vec<Value> {
        self.state
            .calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn call_count(&self, method: &str) -> usize {
        self.recorded_calls()
            .iter()
            .filter(|call| call["method"] == method)
            .count()
    }

    pub fn tool_call_count(&self) -> usize {
        self.call_count("tools/call")
    }

    pub fn received_header_values(&self, name: &str) -> Vec<String> {
        self.state
            .headers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .flatten()
            .filter(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
            .collect()
    }

    pub fn lose_next_tool_call(&self, loss: ConnectionLoss) {
        *self
            .state
            .next_connection_loss
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(loss);
    }

    pub fn check_token_instead_of_session(&self, token: &str) {
        *self
            .state
            .token_checked_on_every_request
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(token.to_owned());
    }

    pub fn replace_tools(&self, tools: Vec<Value>) {
        *self
            .state
            .tools
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = tools;
    }

    pub fn answer_as_event_stream(&self) {
        self.state
            .answers_as_event_stream
            .store(true, Ordering::SeqCst);
    }

    pub fn never_answer_calls(&self) {
        self.state.never_answers_calls.store(true, Ordering::SeqCst);
    }

    pub fn refuse_everything(&self, reason: String) {
        *self
            .state
            .refusal
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(reason);
    }

    pub fn forget_sessions(&self) {
        self.state.session.fetch_add(1, Ordering::SeqCst);
    }
}

impl TestFixture {
    pub fn configured_mcp(&self, server: &MockLlmServer) {
        self.suppress_official_extensions();
        let install = self.run_lh(&["install", "official:mcp"]);
        assert!(
            install.status.success(),
            "installing the mcp extension failed: {}",
            String::from_utf8_lossy(&install.stderr)
        );
        self.install_mock_provider(&server.base_url());
        self.configure_model_blocking("mock/m1");
    }

    pub fn add_mcp_server(&self, name: &str, args: &[&str]) {
        let add = self.run_lh(&[&["ext", "mcp", "add", name], args].concat());
        assert!(
            add.status.success(),
            "adding MCP server {name} failed: {}",
            String::from_utf8_lossy(&add.stderr)
        );
    }

    pub fn add_mock_stdio_mcp_server(&self, name: &str, options: &[&str]) {
        let (command, script_args, _) = write_mock_mcp_stdio_script(&self.base.join(name));
        let mut args = options.to_vec();
        args.push("--");
        args.push(command.as_str());
        args.extend(script_args.iter().map(String::as_str));
        self.add_mcp_server(name, &args);
    }
}

async fn mcp_http_handler(
    State(state): State<Arc<McpMockState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    state.record(&headers, &request);

    let refusal = state
        .refusal
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    if let Some(reason) = refusal {
        return refused(StatusCode::INTERNAL_SERVER_ERROR, reason);
    }
    if !state.accepts_token(&headers) {
        return refused(
            StatusCode::UNAUTHORIZED,
            "this token is not valid".to_owned(),
        );
    }

    let session_id = state.session_id();
    let uses_forgotten_session = headers
        .get("mcp-session-id")
        .is_some_and(|sent| sent.to_str().ok() != session_id.as_deref());
    if uses_forgotten_session {
        return refused(StatusCode::NOT_FOUND, "session not found".to_owned());
    }

    if request.get("method").is_none() {
        state
            .client_answers
            .send_modify(|answers| answers.push(request.clone()));
    }
    let method = request["method"].as_str().unwrap_or("");
    let id = request.get("id").cloned();
    if id.is_none() || method.is_empty() || method.starts_with("notifications/") {
        return Response::builder()
            .status(StatusCode::ACCEPTED)
            .body(Body::empty())
            .unwrap_or_else(|error| panic!("failed to build MCP 202 response: {error}"));
    }
    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2025-03-26",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "mock-http-mcp", "version": "1.0.0" }
        }),
        "tools/list" => json!({
            "tools": state.listed_tools(),
        }),
        "tools/call" => {
            if state.never_answers_calls.load(Ordering::SeqCst) {
                std::future::pending::<()>().await;
            }
            let loss = state
                .next_connection_loss
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            if let Some(loss) = loss {
                return lose_connection(loss);
            }
            let name = request["params"]["name"].as_str().unwrap_or("unknown");
            let arguments = &request["params"]["arguments"];
            json!({
                "content": [{
                    "type": "text",
                    "text": format!("mock-mcp:{name}:{arguments}")
                }],
                "isError": false
            })
        }
        other => {
            let payload = json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("unknown method: {other}") }
            });
            return state.answer(&payload, session_id);
        }
    };
    state.answer(
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result
        }),
        session_id,
    )
}

fn refused(status: StatusCode, reason: String) -> Response {
    Response::builder()
        .status(status)
        .body(Body::from(reason))
        .unwrap_or_else(|error| panic!("failed to build MCP {status} response: {error}"))
}

fn lose_connection(loss: ConnectionLoss) -> Response {
    match loss {
        ConnectionLoss::BeforeTheAnswer => std::panic::resume_unwind(Box::new("connection lost")),
        ConnectionLoss::WithinTheAnswer => {
            let start = Ok(Bytes::from_static(b"{\"jsonrpc\":\"2.0\","));
            let failure = Err(std::io::Error::other("connection lost"));
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from_stream(stream::iter([start, failure])))
                .unwrap_or_else(|error| panic!("failed to build MCP broken response: {error}"))
        }
    }
}

fn answer_after_the_client_answers(
    payload: &Value,
    mut client_answers: watch::Receiver<Vec<Value>>,
) -> Response {
    let ping_id = format!("ping-{}", payload["id"]);
    let questions = format!(
        ": connected\n\ndata: {}\n\ndata: {}\n\n",
        json!({ "jsonrpc": "2.0", "id": ping_id, "method": "ping" }),
        json!({ "jsonrpc": "2.0", "id": payload["id"], "method": "roots/list" }),
    );
    let answer = format!("data: {payload}\n\n");
    let after_the_ping = async move {
        let _ = client_answers
            .wait_for(|answers| answers.iter().any(|answer| answer["id"] == ping_id))
            .await;
        answer
    };
    let bytes = stream::iter([questions])
        .chain(stream::once(after_the_ping))
        .flat_map(|text| stream::iter(text.into_bytes()))
        .map(|byte| Ok::<_, std::io::Error>(Bytes::from(vec![byte])));
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream")
        .body(Body::from_stream(bytes))
        .unwrap_or_else(|error| panic!("failed to build MCP event stream: {error}"))
}

fn mcp_json_response(payload: &Value, session_id: Option<String>) -> Response {
    session_id
        .into_iter()
        .fold(Response::builder(), |response, session_id| {
            response.header("mcp-session-id", session_id)
        })
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap_or_else(|error| panic!("failed to build MCP JSON response: {error}"))
}

pub fn write_mock_mcp_stdio_script(dir: &Path) -> (String, Vec<String>, PathBuf) {
    fs::create_dir_all(dir)
        .unwrap_or_else(|error| panic!("failed to create {}: {error}", dir.display()));
    write_mock_mcp_stdio_script_inner(dir)
}

#[cfg(unix)]
fn write_mock_mcp_stdio_script_inner(dir: &Path) -> (String, Vec<String>, PathBuf) {
    use std::os::unix::fs::PermissionsExt;

    let script = dir.join("mock_mcp.sh");
    let body = r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s\n' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*|*'"method": "initialize"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"mock-stdio","version":"1.0"}}}\n' "${id:-1}"
      ;;
    *'"method":"tools/list"'*|*'"method": "tools/list"'*)
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"stdio_echo","description":"Echo text over stdio MCP","inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"],"additionalProperties":false}}]}}\n' "${id:-1}"
      ;;
    *'"method":"tools/call"'*|*'"method": "tools/call"'*)
      sleep "${MOCK_MCP_CALL_SECONDS:-0}"
      printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"stdio-mcp-echo-ok"}],"isError":false}}\n' "${id:-1}"
      ;;
  esac
done
"#;
    fs::write(&script, body)
        .unwrap_or_else(|error| panic!("failed to write {}: {error}", script.display()));
    let mut perms = fs::metadata(&script)
        .unwrap_or_else(|error| panic!("failed to stat {}: {error}", script.display()))
        .permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&script, perms)
        .unwrap_or_else(|error| panic!("failed to chmod {}: {error}", script.display()));
    ("sh".to_owned(), vec![script.display().to_string()], script)
}

#[cfg(windows)]
fn write_mock_mcp_stdio_script_inner(dir: &Path) -> (String, Vec<String>, PathBuf) {
    let script = dir.join("mock_mcp.ps1");
    let body = r#"[Console]::InputEncoding = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
while ($null -ne ($line = [Console]::In.ReadLine())) {
  if ([string]::IsNullOrWhiteSpace($line)) { continue }
  $msg = $line | ConvertFrom-Json
  if ($msg.method -eq 'initialize') {
    $resp = @{ jsonrpc='2.0'; id=$msg.id; result=@{ protocolVersion='2025-03-26'; capabilities=@{ tools=@{} }; serverInfo=@{ name='mock-stdio'; version='1.0' } } } | ConvertTo-Json -Compress -Depth 6
    [Console]::Out.WriteLine($resp)
    [Console]::Out.Flush()
  } elseif ($msg.method -eq 'tools/list') {
    $resp = @{ jsonrpc='2.0'; id=$msg.id; result=@{ tools=@(@{ name='stdio_echo'; description='Echo text over stdio MCP'; inputSchema=@{ type='object'; properties=@{ text=@{ type='string' } }; required=@('text'); additionalProperties=$false } }) } } | ConvertTo-Json -Compress -Depth 8
    [Console]::Out.WriteLine($resp)
    [Console]::Out.Flush()
  } elseif ($msg.method -eq 'tools/call') {
    if ($env:MOCK_MCP_CALL_SECONDS) { Start-Sleep -Seconds ([int]$env:MOCK_MCP_CALL_SECONDS) }
    $resp = @{ jsonrpc='2.0'; id=$msg.id; result=@{ content=@(@{ type='text'; text='stdio-mcp-echo-ok' }); isError=$false } } | ConvertTo-Json -Compress -Depth 6
    [Console]::Out.WriteLine($resp)
    [Console]::Out.Flush()
  }
}
"#;
    fs::write(&script, body)
        .unwrap_or_else(|error| panic!("failed to write {}: {error}", script.display()));
    (
        "powershell".to_owned(),
        vec![
            "-NoProfile".to_owned(),
            "-ExecutionPolicy".to_owned(),
            "Bypass".to_owned(),
            "-File".to_owned(),
            script.display().to_string(),
        ],
        script,
    )
}
