use std::{
    collections::HashMap,
    io,
};

use axum::{
    body::{Body, Bytes},
    http::{Method, StatusCode, Uri},
    response::Response,
    routing::any,
};
use serde_json::Value;

use super::server::{MockLlmServer, ServerHandle};

pub struct StaticReleaseServer {
    base_url: String,
    _server: ServerHandle,
}

impl StaticReleaseServer {
    pub fn start(routes: HashMap<String, (u16, Vec<u8>)>) -> Self {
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

pub fn static_release_server(routes: HashMap<String, (u16, Vec<u8>)>) -> StaticReleaseServer {
    StaticReleaseServer::start(routes)
}

pub fn captured_json_requests(server: &MockLlmServer) -> Vec<Value> {
    server.captured_json_requests()
}

pub fn request_system_text(request: &Value) -> String {
    request["messages"]
        .as_array()
        .unwrap_or_else(|| panic!("request missing messages array: {request}"))
        .iter()
        .filter(|message| message["role"] == "system")
        .filter_map(|message| message["content"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn request_role_text(request: &Value, role: &str) -> String {
    let mut texts = Vec::new();
    for message in request["messages"]
        .as_array()
        .unwrap_or_else(|| panic!("request missing messages array: {request}"))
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

pub fn request_tool_names(request: &Value) -> Vec<String> {
    request["tools"]
        .as_array()
        .unwrap_or_else(|| panic!("request missing tools array: {request}"))
        .iter()
        .filter_map(|tool| tool.pointer("/function/name").and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}

pub fn tool_output(server: &MockLlmServer, call_id: &str) -> String {
    server
        .recorded_json_requests()
        .iter()
        .flat_map(|request| {
            request["messages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|message| message["role"] == "tool")
                .filter(|message| message["tool_call_id"] == call_id)
                .filter_map(|message| message["content"].as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        })
        .next_back()
        .unwrap_or_else(|| {
            panic!(
                "missing tool output for {call_id}: {:?}",
                server.recorded_requests()
            )
        })
}

pub fn io_other(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}
