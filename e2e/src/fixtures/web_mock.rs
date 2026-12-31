use std::sync::{Arc, Mutex, MutexGuard};

use axum::{
    body::{Body, Bytes},
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::Response,
    routing::any,
};
use serde_json::Value;

use crate::mock_llm::ServerHandle;

#[derive(Clone, Debug)]
pub struct WebRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl WebRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

#[derive(Clone, Debug)]
pub struct WebReply {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

impl WebReply {
    pub fn raw_json(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            headers: vec![(header::CONTENT_TYPE.as_str(), "application/json".to_owned())],
            body: body.into(),
        }
    }

    pub fn json(status: u16, body: &Value) -> Self {
        Self::raw_json(status, body.to_string())
    }

    pub fn with_header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.retain(|(key, _)| *key != name);
        self.headers.push((name, value.to_owned()));
        self
    }
}

type Responder = Box<dyn Fn(&WebRequest) -> WebReply + Send + Sync>;

struct WebMockState {
    requests: Mutex<Vec<WebRequest>>,
    responder: Responder,
}

pub struct MockWebBackendServer {
    base_url: String,
    state: Arc<WebMockState>,
    _server: ServerHandle,
}

impl MockWebBackendServer {
    pub fn start(responder: impl Fn(&WebRequest) -> WebReply + Send + Sync + 'static) -> Self {
        let state = Arc::new(WebMockState {
            requests: Mutex::new(Vec::new()),
            responder: Box::new(responder),
        });
        let app = axum::Router::new()
            .fallback(any(web_mock_handler))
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

    pub fn requests(&self) -> Vec<WebRequest> {
        lock_requests(&self.state).clone()
    }

    pub fn requests_to(&self, method: &str, path: &str) -> Vec<WebRequest> {
        self.requests()
            .into_iter()
            .filter(|request| request.method == method && request.path == path)
            .collect()
    }
}

fn lock_requests(state: &WebMockState) -> MutexGuard<'_, Vec<WebRequest>> {
    state
        .requests
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

async fn web_mock_handler(
    State(state): State<Arc<WebMockState>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let request = WebRequest {
        method: method.to_string(),
        path: uri.path().to_owned(),
        query: uri.query().unwrap_or_default().to_owned(),
        headers: headers
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect(),
        body: String::from_utf8_lossy(&body).into_owned(),
    };
    let reply = tokio::task::spawn_blocking(move || {
        let reply = (state.responder)(&request);
        lock_requests(&state).push(request);
        reply
    })
    .await
    .unwrap_or_else(|error| panic!("the mock web responder failed: {error}"));
    let mut builder = Response::builder()
        .status(StatusCode::from_u16(reply.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR));
    for (name, value) in reply.headers {
        builder = builder.header(name, value);
    }
    builder
        .body(Body::from(reply.body))
        .unwrap_or_else(|error| panic!("failed to build mock web response: {error}"))
}
