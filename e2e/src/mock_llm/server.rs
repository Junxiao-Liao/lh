use std::{
    collections::VecDeque,
    net::TcpListener as StdTcpListener,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread,
    time::Duration,
};

use axum::{
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::Response,
    routing::any,
};
use serde_json::{Value, json};
use tokio::sync::{oneshot, watch};

use crate::failure_details::show;

use super::responses::{
    chat_text_reply, gated_stream_reply, json_response, responses_text_reply, sse_chat_delta,
    sse_chat_finish, text_response, tool_reply,
};

#[derive(Clone)]
pub enum MockTurnReply {
    Hold,
    GatedPartialText {
        prefix: String,
    },
    Text {
        text: String,
        delay_ms: u64,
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
    Raw {
        content_type: &'static str,
        payload: String,
    },
    Status {
        status: u16,
        content_type: &'static str,
        body: String,
    },
}

struct RequestLog {
    entries: Mutex<Vec<CapturedRequest>>,
    ready: Condvar,
    ready_count: watch::Sender<usize>,
}

impl RequestLog {
    fn new() -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
            ready: Condvar::new(),
            ready_count: watch::channel(0).0,
        }
    }
}

#[derive(Clone)]
struct CapturedRequest {
    method: String,
    target: String,
    body: String,
}

struct MockState {
    queue: Mutex<VecDeque<MockTurnReply>>,
    review_reply: String,
    catalog: Option<Value>,
    requests: RequestLog,
    hold_release: watch::Sender<bool>,
}

pub struct MockLlmServer {
    base_url: String,
    state: Arc<MockState>,
    _server: ServerHandle,
}

impl MockLlmServer {
    pub fn start(turns: Vec<MockTurnReply>, review_reply: &str) -> Self {
        Self::start_with_catalog(turns, review_reply, None)
    }

    pub fn start_texts(turns: Vec<MockTurnReply>) -> Self {
        Self::start(turns, "ALLOW")
    }

    pub fn start_with_catalog(
        turns: Vec<MockTurnReply>,
        review_reply: &str,
        catalog: Option<Value>,
    ) -> Self {
        let state = Arc::new(MockState {
            queue: Mutex::new(VecDeque::from(turns)),
            review_reply: review_reply.to_owned(),
            catalog,
            requests: RequestLog::new(),
            hold_release: watch::channel(false).0,
        });
        let app = axum::Router::new()
            .fallback(any(mock_llm_handler))
            .with_state(Arc::clone(&state));
        let server = ServerHandle::start(app);
        Self {
            base_url: server.base_url.clone(),
            state,
            _server: server,
        }
    }

    pub fn base_url(&self) -> String {
        self.base_url.clone()
    }

    pub fn release_holds(&self) {
        self.state.hold_release.send_replace(true);
    }

    pub fn recorded_requests(&self) -> Vec<String> {
        lock_mutex(&self.state.requests.entries)
            .iter()
            .filter(|request| request.method != "GET")
            .map(|request| request.body.clone())
            .collect()
    }

    pub fn captured_requests(&self) -> Vec<String> {
        lock_mutex(&self.state.requests.entries)
            .iter()
            .filter(|request| !is_reviewer_body(&request.body))
            .filter(|request| request.method != "GET")
            .map(|request| request.body.clone())
            .collect()
    }

    pub fn reviewer_request_count(&self) -> usize {
        lock_mutex(&self.state.requests.entries)
            .iter()
            .filter(|request| is_reviewer_body(&request.body))
            .count()
    }

    pub fn captured_paths(&self) -> Vec<String> {
        lock_mutex(&self.state.requests.entries)
            .iter()
            .map(|request| request.target.clone())
            .collect()
    }

    pub fn recorded_json_requests(&self) -> Vec<Value> {
        self.recorded_requests()
            .iter()
            .filter_map(|body| serde_json::from_str(body).ok())
            .collect()
    }

    pub fn captured_json_requests(&self) -> Vec<Value> {
        self.captured_requests()
            .iter()
            .filter_map(|body| serde_json::from_str(body).ok())
            .collect()
    }

    pub fn request_count(&self) -> usize {
        lock_mutex(&self.state.requests.entries)
            .iter()
            .filter(|request| request.method != "GET")
            .count()
    }

    pub fn wait_for_request(&self, timeout: Duration) {
        self.wait_for_requests(1, timeout);
    }

    pub async fn wait_for_requests_async(&self, count: usize, timeout: Duration) {
        let mut receiver = self.state.requests.ready_count.subscribe();
        let changed = receiver.wait_for(|seen| *seen >= count);
        match tokio::time::timeout(timeout, changed).await {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => panic!("mock request watch closed: {error}"),
            Err(_) => panic!(
                "timed out waiting for {count} mock provider requests: {:?}",
                self.recorded_requests()
            ),
        }
    }

    pub fn wait_for_requests(&self, count: usize, timeout: Duration) {
        let mut entries = lock_mutex(&self.state.requests.entries);
        let mut remaining = timeout;
        while body_request_count(&entries) < count {
            let started = std::time::Instant::now();
            let (guard, wait) = self
                .state
                .requests
                .ready
                .wait_timeout(entries, remaining)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            entries = guard;
            if body_request_count(&entries) >= count {
                return;
            }
            if wait.timed_out() {
                panic!(
                    "timed out waiting for {count} mock provider requests: {:?}",
                    entries
                        .iter()
                        .map(|request| request.body.clone())
                        .collect::<Vec<_>>()
                );
            }
            remaining = timeout.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                panic!(
                    "timed out waiting for {count} mock provider requests: {:?}",
                    entries
                        .iter()
                        .map(|request| request.body.clone())
                        .collect::<Vec<_>>()
                );
            }
        }
    }
}

impl Drop for MockLlmServer {
    fn drop(&mut self) {
        self.state.hold_release.send_replace(true);
    }
}

async fn mock_llm_handler(
    State(state): State<Arc<MockState>>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let target = uri
        .path_and_query()
        .map_or_else(|| uri.path().to_owned(), |value| value.as_str().to_owned());
    let body_text = String::from_utf8_lossy(&body).into_owned();
    show(&format!("model asked {method} {target}"), &body_text);
    record_captured_request(&state, &method, &target, &body_text);
    if method == Method::GET
        && target.starts_with("/catalog")
        && let Some(catalog) = &state.catalog
    {
        return json_response(StatusCode::OK, catalog);
    }
    if method == Method::GET && target.ends_with("/models") {
        return default_models_response();
    }
    let body_json: Value = serde_json::from_str(&body_text).unwrap_or(Value::Null);
    if is_reviewer_body(&body_text) {
        return json_response(
            StatusCode::OK,
            &json!({
                "choices": [{
                    "message": { "content": state.review_reply },
                    "finish_reason": "stop"
                }]
            }),
        );
    }
    let reply = lock_mutex(&state.queue)
        .pop_front()
        .unwrap_or(MockTurnReply::Text {
            text: "fallback done".to_owned(),
            delay_ms: 0,
        });
    render_turn_reply(reply, &target, &body_json, &state.hold_release).await
}

fn record_captured_request(state: &MockState, method: &Method, target: &str, body_text: &str) {
    let mut entries = lock_mutex(&state.requests.entries);
    entries.push(CapturedRequest {
        method: method.as_str().to_owned(),
        target: target.to_owned(),
        body: body_text.to_owned(),
    });
    let count = body_request_count(&entries);
    state.requests.ready_count.send_replace(count);
    state.requests.ready.notify_all();
}

fn default_models_response() -> Response {
    json_response(
        StatusCode::OK,
        &json!({
            "data": [{
                "id": "m4",
                "name": "Mock responses catalog model",
                "context_length": 32768,
                "endpoints": ["/api/v1/chat/completions", "/api/v1/responses"],
                "architecture": { "input_modalities": ["text"] }
            }]
        }),
    )
}

async fn render_turn_reply(
    reply: MockTurnReply,
    target: &str,
    body_json: &Value,
    hold_release: &watch::Sender<bool>,
) -> Response {
    match reply {
        MockTurnReply::Hold => {
            let mut release = hold_release.subscribe();
            let _ = release.wait_for(|released| *released).await;
            text_response(StatusCode::OK, "text/event-stream", "")
        }
        MockTurnReply::GatedPartialText { prefix } => {
            gated_stream_reply(sse_chat_delta(&prefix), sse_chat_finish(), hold_release)
        }
        MockTurnReply::Text { text, delay_ms } => {
            if delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            render_text_reply(target, body_json, &text)
        }
        MockTurnReply::ToolCall {
            call_id,
            name,
            args,
        } => tool_reply(target, body_json, &call_id, &name, &args.to_string()),
        MockTurnReply::ToolCallRaw {
            call_id,
            name,
            raw_args,
        } => tool_reply(target, body_json, &call_id, &name, &raw_args),
        MockTurnReply::Raw {
            content_type,
            payload,
        } => text_response(StatusCode::OK, content_type, &payload),
        MockTurnReply::Status {
            status,
            content_type,
            body,
        } => text_response(
            StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            content_type,
            &body,
        ),
    }
}

fn render_text_reply(target: &str, body_json: &Value, text: &str) -> Response {
    if target.ends_with("/responses") {
        responses_text_reply(text)
    } else if body_json.get("stream").and_then(Value::as_bool) != Some(true) {
        json_response(
            StatusCode::OK,
            &json!({
                "choices": [{
                    "message": { "content": text },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 12, "completion_tokens": 5 }
            }),
        )
    } else {
        chat_text_reply(text)
    }
}

fn is_reviewer_body(body: &str) -> bool {
    body.to_ascii_lowercase()
        .contains("command approval reviewer")
}

fn body_request_count(entries: &[CapturedRequest]) -> usize {
    entries
        .iter()
        .filter(|request| request.method != "GET")
        .count()
}

pub(super) fn lock_mutex<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub struct ServerHandle {
    pub base_url: String,
    shutdown: Option<oneshot::Sender<()>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl ServerHandle {
    pub fn start(app: axum::Router) -> Self {
        let listener = StdTcpListener::bind("127.0.0.1:0").unwrap_or_else(|error| {
            panic!("failed to bind mock server: {error}");
        });
        let port = listener.local_addr().map_or(0, |address| address.port());
        listener
            .set_nonblocking(true)
            .unwrap_or_else(|error| panic!("failed to make mock listener nonblocking: {error}"));
        let (shutdown, shutdown_rx) = oneshot::channel();
        let handle = thread::spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => panic!("failed to start mock server runtime: {error}"),
            };
            runtime.block_on(async move {
                let listener = match tokio::net::TcpListener::from_std(listener) {
                    Ok(listener) => listener,
                    Err(error) => panic!("failed to prepare mock listener: {error}"),
                };
                let server = axum::serve(listener, app).with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                });
                if let Err(error) = server.await {
                    panic!("mock server failed: {error}");
                }
            });
        });
        Self {
            base_url: format!("http://127.0.0.1:{port}"),
            shutdown: Some(shutdown),
            handle: Some(handle),
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
