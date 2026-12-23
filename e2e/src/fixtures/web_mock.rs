use std::sync::{Arc, Mutex};

use axum::{
    body::Body,
    extract::State,
    http::{Method, StatusCode, Uri, header},
    response::Response,
    routing::any,
};
use serde_json::json;

use crate::mock_llm::ServerHandle;

struct WebMockState {
    paths: Mutex<Vec<String>>,
}

pub struct MockWebBackendServer {
    base_url: String,
    state: Arc<WebMockState>,
    _server: ServerHandle,
}

impl MockWebBackendServer {
    pub fn start() -> Self {
        let state = Arc::new(WebMockState {
            paths: Mutex::new(Vec::new()),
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

    pub fn recorded_paths(&self) -> Vec<String> {
        self.state
            .paths
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

async fn web_mock_handler(
    State(state): State<Arc<WebMockState>>,
    method: Method,
    uri: Uri,
) -> Response {
    let target = uri
        .path_and_query()
        .map(|value| value.as_str().to_owned())
        .unwrap_or_else(|| uri.path().to_owned());
    state
        .paths
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(format!("{method} {target}"));
    if uri.path() == "/search" {
        let body = json!({
            "results": [{
                "title": "SEARXNG_MOCK_TITLE",
                "url": "https://example.invalid/searxng-result",
                "content": "SEARXNG_MOCK_SNIPPET"
            }]
        });
        return json_ok(body.to_string());
    }
    if uri.path() == "/v1/scrape" {
        let body = json!({
            "success": true,
            "data": {
                "markdown": "FIRECRAWL_MOCK_MARKDOWN_CONTENT",
                "metadata": {
                    "title": "FIRECRAWL_MOCK_TITLE",
                    "sourceURL": "https://example.invalid/firecrawl-page"
                }
            }
        });
        return json_ok(body.to_string());
    }
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from(
            "<html><body><h1>Mock Page</h1><p>WEB_MOCK_HTML_BODY</p></body></html>",
        ))
        .unwrap_or_else(|error| panic!("failed to build mock HTML response: {error}"))
}

fn json_ok(body: String) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap_or_else(|error| panic!("failed to build mock JSON response: {error}"))
}
