use std::{
    collections::VecDeque,
    convert::Infallible,
    io,
    net::TcpListener as StdTcpListener,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use axum::{
    body::{Body, Bytes},
    extract::State,
    http::{Method, StatusCode, Uri, header},
    response::Response,
    routing::any,
};
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio::sync::{oneshot, watch};

#[derive(Clone)]
pub enum MockTurnReply {
    Hold,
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
                .unwrap_or_else(|poisoned| poisoned.into_inner());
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
        let _ = self.state.hold_release.send(true);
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
        .map(|value| value.as_str().to_owned())
        .unwrap_or_else(|| uri.path().to_owned());
    let body_text = String::from_utf8_lossy(&body).into_owned();
    {
        let mut entries = lock_mutex(&state.requests.entries);
        entries.push(CapturedRequest {
            method: method.as_str().to_owned(),
            target: target.clone(),
            body: body_text.clone(),
        });
        let count = body_request_count(&entries);
        let _ = state.requests.ready_count.send(count);
        state.requests.ready.notify_all();
    }
    if method == Method::GET
        && target.starts_with("/catalog")
        && let Some(catalog) = &state.catalog
    {
        return json_response(StatusCode::OK, catalog.clone());
    }
    if method == Method::GET && target.ends_with("/models") {
        return json_response(
            StatusCode::OK,
            json!({
                "data": [{
                    "id": "m4",
                    "name": "Mock responses catalog model",
                    "context_length": 32768,
                    "endpoints": ["/api/v1/chat/completions", "/api/v1/responses"],
                    "architecture": { "input_modalities": ["text"] }
                }]
            }),
        );
    }
    let body_json: Value = serde_json::from_str(&body_text).unwrap_or(Value::Null);
    if is_reviewer_body(&body_text) {
        return json_response(
            StatusCode::OK,
            json!({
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
    match reply {
        MockTurnReply::Hold => {
            let mut release = state.hold_release.subscribe();
            let _ = release.wait_for(|released| *released).await;
            text_response(StatusCode::OK, "text/event-stream", "")
        }
        MockTurnReply::Text { text, delay_ms } => {
            if delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            if target.ends_with("/responses") {
                responses_text_reply(text)
            } else if body_json.get("stream").and_then(Value::as_bool) != Some(true) {
                json_response(
                    StatusCode::OK,
                    json!({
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
        MockTurnReply::ToolCall {
            call_id,
            name,
            args,
        } => tool_reply(&target, &body_json, call_id, name, args.to_string()),
        MockTurnReply::ToolCallRaw {
            call_id,
            name,
            raw_args,
        } => tool_reply(&target, &body_json, call_id, name, raw_args),
        MockTurnReply::Raw {
            content_type,
            payload,
        } => text_response(StatusCode::OK, content_type, &payload),
    }
}

fn is_reviewer_body(body: &str) -> bool {
    body.contains("command approval reviewer")
}

fn body_request_count(entries: &[CapturedRequest]) -> usize {
    entries
        .iter()
        .filter(|request| request.method != "GET")
        .count()
}

fn chat_text_reply(text: String) -> Response {
    let event1 = json!({
        "choices": [{ "delta": { "content": text }, "finish_reason": Value::Null }]
    });
    let event2 = json!({
        "choices": [{ "delta": {}, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 12, "completion_tokens": 5 }
    });
    let sse = format!("data: {event1}\n\ndata: {event2}\n\ndata: [DONE]\n\n");
    text_response(StatusCode::OK, "text/event-stream", &sse)
}

fn tool_reply(
    target: &str,
    body_json: &Value,
    call_id: String,
    name: String,
    arguments: String,
) -> Response {
    if target.ends_with("/responses") {
        responses_tool_reply(call_id, name, arguments)
    } else if body_json.get("stream").and_then(Value::as_bool) != Some(true) {
        json_response(
            StatusCode::OK,
            json!({
                "choices": [{
                    "message": {
                        "tool_calls": [{
                            "id": call_id,
                            "type": "function",
                            "function": { "name": name, "arguments": arguments }
                        }]
                    },
                    "finish_reason": "tool_calls"
                }],
                "usage": { "prompt_tokens": 14, "completion_tokens": 7 }
            }),
        )
    } else {
        chat_tool_reply(call_id, name, arguments)
    }
}

fn chat_tool_reply(call_id: String, name: String, arguments: String) -> Response {
    let event = json!({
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
    let sse = format!("data: {event}\n\ndata: [DONE]\n\n");
    text_response(StatusCode::OK, "text/event-stream", &sse)
}

fn responses_text_reply(text: String) -> Response {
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
    let sse = format!("data: {event1}\n\ndata: {event2}\n\ndata: {event3}\n\n");
    text_response(StatusCode::OK, "text/event-stream", &sse)
}

fn responses_tool_reply(call_id: String, name: String, arguments: String) -> Response {
    let event1 = json!({
        "type": "response.output_item.done",
        "item": {
            "type": "function_call",
            "call_id": call_id,
            "name": name,
            "arguments": arguments
        }
    });
    let event2 = json!({
        "type": "response.completed",
        "response": {
            "usage": { "input_tokens": 14, "output_tokens": 7 }
        }
    });
    let sse = format!("data: {event1}\n\ndata: {event2}\n\n");
    text_response(StatusCode::OK, "text/event-stream", &sse)
}

fn json_response(status: StatusCode, body: Value) -> Response {
    match Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
    {
        Ok(response) => response,
        Err(error) => panic!("failed to build mock JSON response: {error}"),
    }
}

fn text_response(status: StatusCode, content_type: &str, body: &str) -> Response {
    match Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body.to_owned()))
    {
        Ok(response) => response,
        Err(error) => panic!("failed to build mock response: {error}"),
    }
}

fn lock_mutex<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub enum MockChatReply {
    Text(String),
    ToolCall {
        call_id: String,
        name: String,
        args: Value,
    },
}

pub struct MockChatServer {
    inner: MockLlmServer,
}

impl MockChatServer {
    pub fn start(replies: Vec<&str>) -> Self {
        Self::start_replies(
            replies
                .into_iter()
                .map(|reply| MockChatReply::Text(reply.to_owned()))
                .collect(),
        )
    }

    pub fn start_tool_then_text(call_id: &str, name: &str, args: Value, text: &str) -> Self {
        Self::start_replies(vec![
            MockChatReply::ToolCall {
                call_id: call_id.to_owned(),
                name: name.to_owned(),
                args,
            },
            MockChatReply::Text(text.to_owned()),
        ])
    }

    pub fn start_replies(replies: Vec<MockChatReply>) -> Self {
        let turns = replies
            .into_iter()
            .map(|reply| match reply {
                MockChatReply::Text(text) => MockTurnReply::Text { text, delay_ms: 0 },
                MockChatReply::ToolCall {
                    call_id,
                    name,
                    args,
                } => MockTurnReply::ToolCall {
                    call_id,
                    name,
                    args,
                },
            })
            .collect();
        Self {
            inner: MockLlmServer::start(turns, "ALLOW"),
        }
    }

    pub fn base_url(&self) -> String {
        self.inner.base_url()
    }

    pub fn recorded_requests(&self) -> Vec<String> {
        self.inner.recorded_requests()
    }
}

pub struct GatedStreamingChatServer {
    base_url: String,
    state: Arc<GatedState>,
    _server: ServerHandle,
}

struct GatedState {
    turn: AtomicUsize,
    release: watch::Sender<bool>,
    first_chunk: String,
    second_chunk: String,
    follow_up_reply: String,
}

#[derive(Debug)]
pub struct GateAlreadyReleased;

pub struct StreamGate {
    release: watch::Sender<bool>,
    released: Mutex<bool>,
}

impl StreamGate {
    pub fn send(&self, _: ()) -> Result<(), GateAlreadyReleased> {
        let mut released = lock_mutex(&self.released);
        if *released {
            return Err(GateAlreadyReleased);
        }
        *released = true;
        let _ = self.release.send(true);
        Ok(())
    }
}

impl GatedStreamingChatServer {
    pub fn start(
        first_chunk: String,
        second_chunk: String,
        follow_up_reply: String,
    ) -> (Self, StreamGate) {
        let (release, _) = watch::channel(false);
        let state = Arc::new(GatedState {
            turn: AtomicUsize::new(0),
            release: release.clone(),
            first_chunk,
            second_chunk,
            follow_up_reply,
        });
        let app = axum::Router::new()
            .fallback(any(gated_streaming_handler))
            .with_state(Arc::clone(&state));
        let server = ServerHandle::start(app);
        (
            Self {
                base_url: server.base_url.clone(),
                state,
                _server: server,
            },
            StreamGate {
                release,
                released: Mutex::new(false),
            },
        )
    }

    pub fn base_url(&self) -> String {
        self.base_url.clone()
    }
}

impl Drop for GatedStreamingChatServer {
    fn drop(&mut self) {
        let _ = self.state.release.send(true);
    }
}

async fn gated_streaming_handler(State(state): State<Arc<GatedState>>) -> Response {
    let turn_index = state.turn.fetch_add(1, Ordering::SeqCst);
    let gated = turn_index == 0;
    let (first, rest) = if gated {
        let first = sse_chat_delta(&state.first_chunk);
        let rest = format!(
            "{}{}",
            sse_chat_delta(&state.second_chunk),
            sse_chat_finish()
        );
        (first, rest)
    } else {
        let first = sse_chat_delta(&state.follow_up_reply);
        (first, sse_chat_finish())
    };
    let mut release = state.release.subscribe();
    let initial = futures_util::stream::iter(vec![Ok::<Bytes, Infallible>(Bytes::from(first))]);
    let remainder = futures_util::stream::once(async move {
        if gated {
            let _ = release.wait_for(|released| *released).await;
        }
        Ok::<Bytes, Infallible>(Bytes::from(rest))
    });
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream")
        .body(Body::from_stream(initial.chain(remainder)))
        .unwrap_or_else(|error| panic!("failed to build gated streaming response: {error}"))
}

fn sse_chat_delta(text: &str) -> String {
    let payload = json!({
        "choices": [{
            "delta": { "content": text },
            "finish_reason": null
        }]
    });
    format!("data: {payload}\n\n")
}

fn sse_chat_finish() -> String {
    "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":40}}\n\ndata: [DONE]\n\n".to_owned()
}

struct ServerHandle {
    base_url: String,
    shutdown: Option<oneshot::Sender<()>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl ServerHandle {
    fn start(app: axum::Router) -> Self {
        let listener = StdTcpListener::bind("127.0.0.1:0").unwrap_or_else(|error| {
            panic!("failed to bind mock server: {error}");
        });
        let port = listener
            .local_addr()
            .map(|address| address.port())
            .unwrap_or(0);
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

pub struct StaticReleaseServer {
    base_url: String,
    _server: ServerHandle,
}

impl StaticReleaseServer {
    pub fn start(routes: std::collections::HashMap<String, (u16, Vec<u8>)>) -> Self {
        let app = axum::Router::new()
            .fallback(any(move |method: Method, uri: Uri, body: Bytes| {
                let routes = routes.clone();
                async move {
                    let _ = (method, body);
                    let path = uri.path().to_owned();
                    let (status, bytes) = routes
                        .get(&path)
                        .cloned()
                        .unwrap_or_else(|| (404, b"not found".to_vec()));
                    Response::builder()
                        .status(
                            StatusCode::from_u16(status)
                                .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                        )
                        .body(Body::from(bytes))
                        .unwrap_or_else(|error| panic!("failed to build static response: {error}"))
                }
            }))
            .with_state(());
        let server = ServerHandle::start(app);
        Self {
            base_url: server.base_url.clone(),
            _server: server,
        }
    }

    pub fn base_url(&self) -> String {
        self.base_url.clone()
    }
}

pub fn static_release_server(
    routes: std::collections::HashMap<String, (u16, Vec<u8>)>,
) -> StaticReleaseServer {
    StaticReleaseServer::start(routes)
}

pub fn io_other(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}
